// SPDX-License-Identifier: GPL-3.0-or-later

use std::{fs::{self, File}, io::{self, Read}, path::PathBuf, sync::{Arc, atomic::Ordering}};

use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WebviewWindow, ipc::Channel};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::{Destination, windows_component}};
use super::{batch, extract::{self, ExtractError}, storage};

const PAGE: u64 = 200;
const CHUNK: i64 = 48;
const MAX_TEXT_PREVIEW: u64 = 64 * 1024;
const MAX_IMAGE_PREVIEW: u64 = 8 * 1024 * 1024;
const MAX_VOICE_PREVIEW: u64 = 16 * 1024 * 1024;
const FILTER: &str = "flags=1
    AND (?1='' OR instr(lower(CAST(domain AS TEXT)), lower(?1))>0 OR instr(lower(CAST(relativePath AS TEXT)), lower(?1))>0)
    AND (?2=0 OR (?2=4 AND lower(substr(relativePath,-4))='.m4a'
        AND instr(lower(relativePath), '.composition/')=0 AND (
            (domain='MediaDomain' AND relativePath GLOB 'Media/Recordings/*')
            OR (domain='HomeDomain' AND relativePath GLOB 'Library/Recordings/*')
            OR (lower(domain)='appdomain-com.apple.voicememos'
                AND relativePath GLOB 'Library/Application Support/com.apple.voicememos/Recordings/*')
            OR (lower(domain)='appdomaingroup-group.com.apple.voicememos.shared'
                AND relativePath GLOB 'Recordings/*')
        )) OR ?2=CASE
        WHEN domain='HomeDomain' AND substr(relativePath,1,10)='Documents/' THEN 1
        WHEN domain='CameraRollDomain' AND substr(relativePath,1,11)='Media/DCIM/' THEN 2 ELSE 3 END)";
const COLUMNS: &str = "rowid,
    CASE WHEN typeof(domain)='text' AND length(domain) BETWEEN 1 AND 200 THEN domain ELSE '' END,
    CASE WHEN typeof(relativePath)='text' AND length(relativePath) BETWEEN 1 AND 16000 THEN relativePath ELSE '' END,
    CASE WHEN typeof(fileID)='text' AND length(fileID)=40 THEN fileID ELSE '' END";

#[derive(Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Category { #[default] All, Documents, Camera, Other, VoiceMemos }

#[derive(Default, Deserialize)]
pub(crate) struct Filter { #[serde(default)] query: String, #[serde(default)] category: Category }

impl Filter {
    fn values(&self) -> Result<(&str, u8), ExtractError> {
        let query = self.query.trim();
        if query.chars().count() > 160 || query.chars().any(char::is_control) { return Err(ExtractError::InvalidSelection); }
        Ok((query, self.category as u8))
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Scope {
    Selected { ids: Vec<String> },
    Matched { filter: Filter },
    Category { category: Category },
    All,
}

enum Query { Selected(Vec<i64>), Filter(Filter) }

impl Scope {
    fn resolve(self) -> Result<Query, ExtractError> {
        Ok(match self {
            Self::Selected { ids } => {
                let mut ids = ids.iter().map(|id| parse_id(id)).collect::<Result<Vec<_>, _>>()?;
                ids.sort_unstable();
                ids.dedup();
                Query::Selected(ids)
            }
            Self::Matched { filter } => Query::Filter(filter),
            Self::Category { category } => Query::Filter(Filter { category, ..Filter::default() }),
            Self::All => Query::Filter(Filter::default()),
        })
    }
}

#[derive(Serialize)]
pub(crate) struct Row { id: String, domain: String, path: String, safe: bool }

struct Entry { id: i64, domain: String, path: String, file: String, record: Option<Zeroizing<Vec<u8>>> }

impl Entry {
    fn row(&self) -> Row {
        Row { id: self.id.to_string(), domain: self.domain.clone(), path: self.path.clone(), safe: self.safe() }
    }

    fn attributes(&self) -> Option<super::encrypted::format::FileAttributes> {
        self.record.as_deref().and_then(|bytes| super::encrypted::format::file_attributes(bytes))
    }

    fn safe(&self) -> bool {
        self.file.len() == 40 && self.file.bytes().all(|c| c.is_ascii_hexdigit())
            && windows_component(&self.domain) && !self.domain.starts_with('.')
            && self.path.split('/').all(|name| windows_component(name) && !name.starts_with('.'))
    }
}

#[derive(Serialize)]
pub(crate) struct Page { entries: Vec<Row>, total: u64, number: u64, size: u64 }

#[derive(Serialize)]
pub(crate) struct Preview {
    row: Row, bytes: Option<u64>, text: Option<String>, image: Option<Vec<u8>>, status: &'static str,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome { Saved, Skipped, Missing, Corrupt, Unsupported, Failed }

#[derive(Serialize)]
struct ResultRow { id: String, status: Outcome }

#[derive(Default, Clone, Serialize)]
pub(crate) struct Progress {
    total: u64, done: u64, saved: u64, skipped: u64, missing: u64, corrupt: u64, unsupported: u64, failed: u64,
    cancelled: bool,
}

#[derive(Serialize)]
pub(crate) struct Event { progress: Progress, items: Vec<ResultRow> }

enum Source {
    Plain { root: Arc<Destination>, token: Uuid, _pin: File },
    Encrypted { root: Arc<Destination>, token: Uuid },
}

impl Source {
    fn get(desktop: &Desktop, token: Uuid, encrypted: bool) -> Result<Self, ExtractError> {
        if encrypted {
            let root = desktop.encrypted_backups.batch_root(token).map_err(batch::map_encrypted)?;
            return Ok(Self::Encrypted { root, token });
        }
        let root = desktop.backups.external_selection.lock().map_err(|_| ExtractError::Unavailable)?
            .as_ref().filter(|active| active.token == token)
            .map(|active| active.directory.clone()).ok_or(ExtractError::InvalidSelection)?;
        let pin = plain_pin(&root)?;
        Ok(Self::Plain { root, token, _pin: pin })
    }

    fn root(&self) -> &Destination {
        match self { Self::Plain { root, .. } | Self::Encrypted { root, .. } => root }
    }

    fn read<T>(&self, desktop: &Desktop, callback: impl FnOnce(&Connection) -> Result<T, ExtractError>) -> Result<T, ExtractError> {
        match self {
            Self::Plain { root, .. } => callback(&plain_db(root)?),
            Self::Encrypted { token, .. } => desktop.encrypted_backups.read_library(*token, callback),
        }
    }
}

fn plain_pin(root: &Destination) -> Result<File, ExtractError> {
    storage::inspect_snapshot(&root.path, None)?;
    let file = storage::pin_readonly_manifest(&root.path.join("Manifest.db"))?;
    storage::require_no_sidecars(&root.path)?;
    Ok(file)
}

fn plain_db(root: &Destination) -> Result<Connection, ExtractError> {
    let conn = Connection::open_with_flags(root.path.join("Manifest.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.pragma_update(None, "trusted_schema", false)?;
    conn.pragma_update(None, "query_only", true)?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(conn)
}

impl From<rusqlite::Error> for ExtractError {
    fn from(_: rusqlite::Error) -> Self { Self::Corrupt }
}

pub(super) fn validate_plain(root: &Destination) -> Result<File, ExtractError> {
    let pin = plain_pin(root)?;
    let db = plain_db(root)?;
    let result: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if result != "ok" { return Err(ExtractError::Corrupt); }
    db.query_row("SELECT 1 FROM pragma_table_list('Files') WHERE schema='main' AND type='table'", [], |_| Ok(()))?;
    db.prepare(&format!("SELECT {COLUMNS} FROM Files WHERE flags=1 LIMIT 0"))?;
    Ok(pin)
}

fn count(conn: &Connection, filter: &Filter) -> Result<u64, ExtractError> {
    let values = filter.values()?;
    Ok(conn.query_row(&format!("SELECT count(*) FROM Files WHERE {FILTER}"), params![values.0, values.1], |row| row.get::<_, i64>(0))? as u64)
}

fn parse_id(id: &str) -> Result<i64, ExtractError> {
    id.parse().map_err(|_| ExtractError::InvalidSelection)
}

fn record_column(conn: &Connection) -> Result<&'static str, ExtractError> {
    let found: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('Files') WHERE name='file')", [], |row| row.get(0))?;
    Ok(if found { "CASE WHEN typeof(file)='blob' AND length(file)<=131072 THEN file END" } else { "NULL" })
}

fn string(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<String> {
    Ok(row.get_ref(column)?.as_str().unwrap_or_default().to_owned())
}

fn entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry { id: row.get(0)?, domain: string(row, 1)?, path: string(row, 2)?, file: string(row, 3)?,
        record: row.get::<_, Option<Vec<u8>>>(4)?.map(Zeroizing::new) })
}

fn one(conn: &Connection, id: i64) -> Result<Entry, ExtractError> {
    row_at(conn, id, Category::All)
}

fn row_at(conn: &Connection, id: i64, category: Category) -> Result<Entry, ExtractError> {
    let field = record_column(conn)?;
    conn.query_row(&format!("SELECT {COLUMNS}, {field} FROM Files WHERE rowid=?3 AND {FILTER}"),
        params!["", category as u8, id], entry)
        .map_err(|err| if matches!(err, rusqlite::Error::QueryReturnedNoRows) { ExtractError::MissingFiles } else { err.into() })
}

async fn access<T: Send + 'static>(
    window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid, encrypted: bool,
    action: impl FnOnce(&Desktop, Source) -> Result<T, ExtractError> + Send + 'static,
) -> Result<T, ExtractError> {
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ExtractError::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let source = Source::get(&desktop, token, encrypted)?;
        action(&desktop, source)
    }).await.map_err(|_| ExtractError::Unavailable)?
}

#[tauri::command]
pub(crate) async fn backup_library_page(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, filter: Filter, number: u64,
) -> Result<Page, ExtractError> {
    access(window, desktop, token, encrypted, move |desktop, source| source.read(desktop, |db| {
        let total = count(db, &filter)?;
        let number = number.min(total.saturating_sub(1) / PAGE);
        let (query, category) = filter.values()?;
        let mut statement = db.prepare(&format!(
            "SELECT {COLUMNS}, NULL FROM Files WHERE {FILTER} ORDER BY rowid LIMIT ?3 OFFSET ?4"
        ))?;
        let entries = statement.query_map(params![query, category, PAGE as i64, (number * PAGE) as i64], entry)?
            .map(|row| row.map(|value| value.row())).collect::<Result<_, _>>()?;
        Ok(Page { entries, total, number, size: PAGE })
    })).await
}

#[tauri::command]
pub(crate) async fn backup_library_count(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, scope: Scope,
) -> Result<u64, ExtractError> {
    let query = scope.resolve()?;
    access(window, desktop, token, encrypted, move |desktop, source| {
        source.read(desktop, |db| total(db, &query))
    }).await
}

fn total(db: &Connection, query: &Query) -> Result<u64, ExtractError> {
    match query { Query::Selected(ids) => Ok(ids.len() as u64), Query::Filter(filter) => count(db, filter) }
}

fn image_candidate(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, suffix)|
        ["jpg", "jpeg", "png"].iter().any(|value| value.eq_ignore_ascii_case(suffix)))
}

fn text_candidate(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, suffix)| {
        ["txt","md","csv","tsv","json","xml","log","ini"].iter().any(|value| value.eq_ignore_ascii_case(suffix))
    })
}

#[tauri::command]
pub(crate) async fn preview_backup_original(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, id: String,
) -> Result<Preview, ExtractError> {
    let id = parse_id(&id)?;
    access(window, desktop, token, encrypted, move |desktop, source| {
        let value = source.read(desktop, |db| one(db, id))?;
        let row = value.row();
        let image_request = image_candidate(&row.path);
        let limit = if image_request { MAX_IMAGE_PREVIEW }
            else if text_candidate(&row.path) { MAX_TEXT_PREVIEW } else { 0 };
        let result = if !row.safe {
            Err(ExtractError::InvalidSelection)
        } else {
            match &source {
                Source::Plain { root, .. } => preview_plain(root, &value, limit),
                Source::Encrypted { token, .. } => desktop.encrypted_backups.preview_library(
                    *token, &value.file, value.record.as_deref().map(Vec::as_slice), limit,
                ),
            }
        };
        let (bytes, body, status) = match result {
            Ok((bytes, body)) => (Some(bytes), body, "readable"),
            Err(ExtractError::MissingFiles) => (None, None, "missing"),
            Err(ExtractError::Corrupt) => (None, None, "corrupt"),
            Err(ExtractError::InvalidSelection) => (None, None, "unsupported"),
            Err(error) => return Err(error),
        };
        let mut text = None;
        let mut image = None;
        if let Some(body) = body {
            if image_request { image = crate::thumbnail::decode_local_thumbnail(&row.path, &body).ok(); }
            else { text = preview_text(&body); }
        }
        Ok(Preview { row, bytes, text, image, status })
    }).await
}

pub(super) type PreviewBody = (u64, Option<Zeroizing<Vec<u8>>>);

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum VoiceError { Source(ExtractError), TooLarge(&'static str) }

#[tauri::command]
pub(crate) async fn read_backup_voice_memo(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, id: String,
) -> Result<tauri::ipc::Response, VoiceError> {
    let id = parse_id(&id).map_err(VoiceError::Source)?;
    let reading = access(window, desktop, token, encrypted, move |desktop, source| {
        let entry = source.read(desktop, |db| row_at(db, id, Category::VoiceMemos))?;
        if !entry.safe() { return Err(ExtractError::InvalidSelection); }
        let (_, body) = match &source {
            Source::Plain { root, .. } => preview_plain(root, &entry, MAX_VOICE_PREVIEW)?,
            Source::Encrypted { token, .. } => desktop.encrypted_backups.preview_library(
                *token, &entry.file, entry.record.as_deref().map(Vec::as_slice), MAX_VOICE_PREVIEW,
            )?,
        };
        super::content::verify_session_active(desktop, token, encrypted)?;
        let Some(body) = body else { return Ok(None); };
        if !has_iso_audio_header(&body) { return Err(ExtractError::Corrupt); }
        Ok(Some(tauri::ipc::Response::new(body.to_vec())))
    }).await.map_err(VoiceError::Source)?;
    reading.ok_or(VoiceError::TooLarge("too_large"))
}

fn has_iso_audio_header(bytes: &[u8]) -> bool {
    let Some(header) = bytes.get(..16) else { return false; };
    let box_size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
    (16..bytes.len()).contains(&box_size) && &header[4..8] == b"ftyp"
}

fn preview_plain(root: &Destination, entry: &Entry, limit: u64) -> Result<PreviewBody, ExtractError> {
    let file = extract::open_payload(root, &entry.file)?.file;
    let size = file.metadata()?.len();
    let attributes = plain_attributes(entry, size)?;
    if limit == 0 || size > limit { return Ok((size, None)); }
    let mut bytes = Zeroizing::new(Vec::with_capacity(size as usize));
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size || attributes.and_then(|file| file.digest).is_some_and(|expected|
        ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &bytes).as_ref() != expected) {
        return Err(ExtractError::Corrupt);
    }
    Ok((size, Some(bytes)))
}

fn plain_attributes(entry: &Entry, size: u64) -> Result<Option<super::encrypted::format::FileAttributes>, ExtractError> {
    let attributes = entry.attributes();
    if let Some(value) = &attributes {
        if value.mode.is_some_and(|mode| mode & 0o170000 != 0o100000) { return Err(ExtractError::InvalidSelection); }
        if value.bytes.is_some_and(|bytes| bytes != size) { return Err(ExtractError::Corrupt); }
    }
    Ok(attributes)
}

fn preview_text(bytes: &[u8]) -> Option<String> {
    std::str::from_utf8(bytes).ok().filter(|text|
        !text.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')))
        .map(|text| text.trim_start_matches('\u{feff}').to_owned())
}

#[tauri::command]
pub(crate) async fn export_backup_library(window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid,
    encrypted: bool, operation: Uuid, scope: Scope, simplified_chinese: bool, events: Channel<Event>,
) -> Result<Option<Progress>, ExtractError> {
    let query = scope.resolve()?;
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ExtractError::Busy)?;
    let (stop, _running) = desktop.backup_batches.begin(operation)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(path) = &audit { ensure_directory(path).map_err(|_| ExtractError::InvalidDestination)?; }
    let app = window.app_handle().clone();
    let start = audit.clone();
    let Some(path) = local_tools::pick(window, move |owner| folder_picker::choose(owner, start.as_deref(), simplified_chinese))
        .await.map_err(|_| ExtractError::Unavailable)? else { return Ok(None); };
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let source = Source::get(&desktop, token, encrypted)?;
        let target = batch::approved_destination(source.root(), &path, audit.as_deref())?;
        let stopped = || stop.load(Ordering::Acquire);
        let count = source.read(&desktop, |db| total(db, &query))?;
        let mut progress = Progress { total: count, ..Progress::default() };
        events.send(Event { progress: progress.clone(), items: Vec::new() }).map_err(|_| ExtractError::Cancelled)?;
        let mut cursor = None;
        while !stopped() && progress.done < count {
            let entries = source.read(&desktop, |db| next(db, &query, cursor, progress.done as usize))?;
            if entries.is_empty() { return Err(ExtractError::Corrupt); }
            let mut items = Vec::with_capacity(entries.len());
            for (id, value) in entries {
                if stopped() { break; }
                cursor = Some(id);
                let result = value.and_then(|value| save(&desktop, &source, &target, &value, &stopped));
                let status = match result {
                    Ok(()) => { progress.saved += 1; Outcome::Saved }
                    Err(ExtractError::Exists) => { progress.skipped += 1; Outcome::Skipped }
                    Err(ExtractError::MissingFiles) => { progress.missing += 1; Outcome::Missing }
                    Err(ExtractError::Corrupt) => { progress.corrupt += 1; Outcome::Corrupt }
                    Err(ExtractError::InvalidSelection) => { progress.unsupported += 1; Outcome::Unsupported }
                    Err(ExtractError::Cancelled) => { progress.cancelled = true; break; }
                    Err(_) => { progress.failed += 1; Outcome::Failed }
                };
                progress.done += 1;
                items.push(ResultRow { id: id.to_string(), status });
            }
            if events.send(Event { progress: progress.clone(), items }).is_err() {
                progress.cancelled = true;
                break;
            }
            if progress.cancelled { break; }
        }
        progress.cancelled |= stopped() && progress.done < count;
        Ok(Some(progress))
    }).await.map_err(|_| ExtractError::Unavailable)?
}

type Batch = Vec<(i64, Result<Entry, ExtractError>)>;

fn next(db: &Connection, query: &Query, cursor: Option<i64>, done: usize) -> Result<Batch, ExtractError> {
    if let Query::Selected(ids) = query {
        return Ok(ids.iter().skip(done).take(CHUNK as usize).map(|id| (*id, one(db, *id))).collect());
    }
    let Query::Filter(filter) = query else { unreachable!() };
    let (query, category) = filter.values()?;
    let record = record_column(db)?;
    let lower_bound = if cursor.is_some() { "AND rowid>?3" } else { "AND ?3 IS NULL" };
    let mut stmt = db.prepare(&format!(
        "SELECT {COLUMNS}, {record} FROM Files WHERE {FILTER} {lower_bound} ORDER BY rowid LIMIT ?4"
    ))?;
    Ok(stmt.query_map(params![query, category, cursor, CHUNK], entry)?
        .map(|row| row.map(|value| (value.id, Ok(value)))).collect::<Result<_, _>>()?)
}

#[derive(Default)]
struct CreatedFolders(Vec<PathBuf>);

impl Drop for CreatedFolders {
    fn drop(&mut self) {
        for path in self.0.iter().rev() { let _ = fs::remove_dir(path); }
    }
}

struct Output {
    folder: Destination,
    name: String,
    _created: CreatedFolders,
}

fn destination_for(target: &Destination, source: &Destination, entry: &Entry) -> Result<Output, ExtractError> {
    if !entry.safe() { return Err(ExtractError::InvalidSelection); }
    if source.contains(target).map_err(|_| ExtractError::InvalidDestination)? {
        return Err(ExtractError::InvalidDestination);
    }
    let mut parts = entry.path.split('/').collect::<Vec<_>>();
    let name = parts.pop().ok_or(ExtractError::InvalidSelection)?;
    if parts.len() > 96 { return Err(ExtractError::InvalidSelection); }
    let mut created = CreatedFolders::default();
    let mut dir = Destination::open(&target.path).map_err(|_| ExtractError::InvalidDestination)?;
    for part in std::iter::once(entry.domain.as_str()).chain(parts) {
        let child = dir.path.join(part);
        match fs::create_dir(&child) {
            Ok(()) => created.0.push(child.clone()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(ExtractError::InvalidDestination),
        }
        let opened = Destination::open(&child).map_err(|_| ExtractError::InvalidDestination)?;
        if source.contains(&opened).map_err(|_| ExtractError::InvalidDestination)? {
            return Err(ExtractError::InvalidDestination);
        }
        dir = opened;
    }
    Ok(Output { folder: dir, name: name.into(), _created: created })
}

fn save(desktop: &Desktop, source: &Source, target: &Destination, entry: &Entry, stopped: &impl Fn() -> bool) -> Result<(), ExtractError> {
    if !entry.safe() { return Err(ExtractError::InvalidSelection); }
    match source {
        Source::Plain { root, token, .. } => {
            let payload = extract::open_payload(root, &entry.file)?;
            let file = payload.file;
            let attributes = plain_attributes(entry, file.metadata()?.len())?;
            let digest = attributes.and_then(|value| value.digest);
            let output = destination_for(target, root, entry)?;
            extract::write_verified(&output.folder, &output.name, stopped,
                |out| extract::copy_source_with_digest(&file, out, stopped, digest), |stage, target| {
                    let active = desktop.backups.external_selection.lock().map_err(|_| ExtractError::Unavailable)?;
                    if !active.as_ref().is_some_and(|value| value.token == *token) || stopped() { return Err(ExtractError::Cancelled); }
                    extract::publish(stage, target)
                })?;
        }
        Source::Encrypted { root, token } => {
            let output = destination_for(target, root, entry)?;
            desktop.encrypted_backups.save_library(*token, &entry.file, entry.record.as_deref().map(Vec::as_slice), &output.folder, &output.name, stopped)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_voice_memos_to_recording_paths_and_checks_the_container_header() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER)").unwrap();
        for (domain, path) in [
            ("MediaDomain", "Media/Recordings/Tone.M4A"),
            ("HomeDomain", "Library/Recordings/Tone.m4a"),
            ("AppDomain-com.apple.VoiceMemos", "Library/Application Support/com.apple.voicememos/Recordings/Tone.m4a"),
            ("AppDomainGroup-group.com.apple.VoiceMemos.shared", "Recordings/Tone.m4a"),
            ("MediaDomain", "Media/Recordings/Tone.composition/part.m4a"),
            ("HomeDomain", "Documents/Tone.m4a"),
        ] {
            db.execute("INSERT INTO Files VALUES (?1, ?2, ?3, 1)", params!["1".repeat(40), domain, path]).unwrap();
        }
        let voice = Filter { query: "tone".into(), category: Category::VoiceMemos };
        assert_eq!(count(&db, &voice).unwrap(), 4);
        assert!(row_at(&db, 4, Category::VoiceMemos).is_ok());
        assert!(matches!(row_at(&db, 5, Category::VoiceMemos), Err(ExtractError::MissingFiles)));
        assert!(has_iso_audio_header(b"\0\0\0\x10ftypM4A \0\0\0\0more"));
        assert!(!has_iso_audio_header(b"\0\0\x01\x10ftypM4A \0\0\0\0more"));
    }

    #[test]
    fn searches_and_iterates_the_full_manifest_with_an_exact_total() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER)").unwrap();
        for number in 0..420 {
            db.execute("INSERT INTO Files VALUES (?1,?2,?3,1)",
                params![format!("{number:040x}"), "AppDomain-synthetic", format!("Library/Original-{number:03}.txt")]).unwrap();
        }
        db.execute("INSERT INTO Files VALUES ('outside', 'HomeDomain', 'Documents/dir', 2)", []).unwrap();
        let all = Filter::default();
        assert_eq!(count(&db, &all).unwrap(), 420);
        let needle = Filter { query: "ORIGINAL-405".into(), category: Category::Other };
        assert_eq!(count(&db, &needle).unwrap(), 1);
        let query = Query::Filter(all);
        let mut cursor = None;
        let mut received = Vec::new();
        loop {
            let batch = next(&db, &query, cursor, received.len()).unwrap();
            assert!(batch.len() <= CHUNK as usize);
            if batch.is_empty() { break; }
            cursor = batch.last().map(|(id, _)| *id);
            received.extend(batch.into_iter().map(|(id, _)| id));
        }
        assert_eq!(received, (1..=420).collect::<Vec<_>>());
    }

    #[test]
    fn preserves_deep_paths_and_removes_empty_directories_after_failure() {
        let work = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let temp = tempfile::tempdir_in(work).unwrap();
        let source = Destination::open(temp.path()).unwrap();
        let root = temp.path().join("export");
        fs::create_dir(&root).unwrap();
        let root = Destination::open(&root).unwrap();

        let mut entry = Entry { id: 1, domain: "AppDomain-synthetic".into(),
            path: format!("Library/{}Original.txt", "NestedFolder/".repeat(15)),
            file: format!("{:040x}", 1), record: None };
        assert!(matches!(destination_for(&root, &source, &entry), Err(ExtractError::InvalidDestination)));
        let src = temp.path().join("source");
        fs::create_dir(&src).unwrap();
        let source = Destination::open(&src).unwrap();
        {
            let output = destination_for(&root, &source, &entry).unwrap();
            let result = extract::write_verified(&output.folder, &output.name, &|| false,
                |out| extract::transfer(&b"verified path"[..], out, &|| false), extract::publish).unwrap();
            assert_eq!(serde_json::to_value(result).unwrap()["name"], "Original.txt");
            assert_eq!(fs::read(output.folder.path.join(&output.name)).unwrap(), b"verified path");
        }
        entry.domain = "EmptyDomain".into();
        let output = destination_for(&root, &source, &entry).unwrap();
        drop(output);
        assert!(!root.path.join(&entry.domain).exists());
        entry.path = "Library/../escape.txt".into();
        assert!(matches!(destination_for(&root, &source, &entry), Err(ExtractError::InvalidSelection)));
    }
}

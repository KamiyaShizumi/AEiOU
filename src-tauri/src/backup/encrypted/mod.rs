// SPDX-License-Identifier: GPL-3.0-or-later

mod crypto;
pub(super) mod format;

use std::{collections::BTreeMap, fs::{self, File, OpenOptions}, io::{self, Read}, path::Path, sync::{Arc, Mutex}};

use plist::Value;
use ring::digest;
use serde::Serialize;
use tauri::{State, WebviewWindow};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::{Destination, windows_component}, platform::is_redirected_directory};
use super::{BackupInspection, batch, external, extract, storage};
use format::{KeyBag, Record};

const MAX_LIST: usize = 200;
const MAX_MANIFEST: u64 = 256 * 1024 * 1024;
const MAX_FILE: usize = 32 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Error { Busy, Locked, IncorrectPassword, Damaged, Unsupported, Unavailable, TooLarge, Missing, Exists, Destination }

#[derive(Default)]
pub(crate) struct EncryptedBackups {
    state: Mutex<Selection>,
}

#[derive(Default)]
struct Selection {
    token: Option<Uuid>,
    folder: Option<Arc<Destination>>,
    session: Option<Session>,
}

struct Session { entries: Vec<Entry>, keys: BTreeMap<u32, crypto::Secret>, manifest: Zeroizing<Vec<u8>> }

struct Entry { id: String, domain: String, path: String, record: Option<Record> }

impl Drop for Entry {
    fn drop(&mut self) {
        self.id.zeroize();
        self.domain.zeroize();
        self.path.zeroize();
    }
}

#[derive(Serialize)]
struct FileRow { domain: String, path: String, save: bool }

#[derive(Serialize)]
pub(crate) struct Listing { entries: Vec<FileRow>, limited: bool }

fn is_safe_file(domain: &str, path: &str) -> bool {
    batch::name(domain, path).is_some()
}

fn open_file(root: &Destination, name: &str, maximum: u64) -> Result<(File, u64), Error> {
    let path = root.path.join(name);
    let info = fs::symlink_metadata(&path).map_err(input_error)?;
    if !info.is_file() || is_redirected_directory(&info) { return Err(Error::Damaged); }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(input_error)?;
    let info = file.metadata().map_err(input_error)?;
    if !info.is_file() || is_redirected_directory(&info) { return Err(Error::Damaged); }
    if info.len() > maximum { return Err(Error::TooLarge); }
    Ok((file, info.len()))
}

fn input_error(error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::NotFound { Error::Missing } else { Error::Damaged }
}

fn blob(file: &File, size: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(size + 1).read_to_end(&mut bytes).map_err(input_error)?;
    if bytes.len() as u64 != size { return Err(Error::Damaged); }
    Ok(bytes)
}

fn open_snapshot(root: &Destination, password: &[u8]) -> Result<(Session, Listing), Error> {
    match storage::inspect_snapshot(&root.path, None) {
        Err(BackupInspection::Encrypted) => {}
        Ok(()) => return Err(Error::Unsupported),
        _ => return Err(Error::Damaged),
    }
    let (manifest, size) = open_file(root, "Manifest.plist", 2 * 1024 * 1024)?;
    let value = Value::from_reader(io::Cursor::new(blob(&manifest, size)?)).map_err(|_| Error::Damaged)?;
    let info = value.as_dictionary().ok_or(Error::Damaged)?;
    if info.get("IsEncrypted").and_then(Value::as_boolean) != Some(true) { return Err(Error::Damaged); }
    let data = info.get("BackupKeyBag").and_then(Value::as_data).ok_or(Error::Unsupported)?;
    let bag = KeyBag::parse(data)?;
    let (key_class, manifest_key) = format::class_and_key(info.get("ManifestKey").ok_or(Error::Unsupported)?)?;

    let (file, size) = open_file(root, "Manifest.db", MAX_MANIFEST + 16)?;
    if size < 512 || size % 16 != 0 { return Err(Error::Damaged); }
    let keys = bag.unlock(password)?;
    let wrapping_key = keys.get(&key_class).ok_or(Error::Unsupported)?;
    let manifest_key = crypto::unwrap(wrapping_key, manifest_key)?.ok_or(Error::Damaged)?;
    let mut plaintext = Zeroizing::new(blob(&file, size)?);
    crypto::cbc_in_place(&manifest_key, &mut plaintext)?;
    let (entries, limited) = format::with_manifest(&mut plaintext, true, |db| {
        let mut statement = db.prepare(
            "SELECT fileID, domain, relativePath, CASE WHEN length(file)<=131072 THEN file END
                FROM Files WHERE flags=1 AND length(domain) BETWEEN 1 AND 120
                  AND length(relativePath) BETWEEN 1 AND 512
                ORDER BY domain, relativePath, fileID LIMIT 201"
        ).map_err(|_| Error::Unsupported)?;
        let mut rows = statement.query([]).map_err(|_| Error::Damaged)?;
        let mut entries = Vec::new();
        let mut examined = 0;
        while let Some(row) = rows.next().map_err(|_| Error::Damaged)? {
            if examined == MAX_LIST { return Ok((entries, true)); }
            examined += 1;
            let (id, domain, path): (String, String, String) = (
                row.get(0).map_err(|_| Error::Damaged)?,
                row.get(1).map_err(|_| Error::Damaged)?,
                row.get(2).map_err(|_| Error::Damaged)?
            );
            if !storage::allowed_manifest_path(&domain, &path) { continue; }
            let record = if id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) && is_safe_file(&domain, &path) {
                row.get_ref(3).ok().and_then(|value| value.as_blob().ok())
                    .and_then(format::regular_record).filter(|record| record.bytes <= MAX_FILE && keys.contains_key(&record.class))
            } else { None };
            entries.push(Entry { id, domain, path, record });
        }
        Ok((entries, false))
    })?;
    let listing = Listing { entries: entries.iter().map(|entry| FileRow {
        domain: entry.domain.clone(), path: entry.path.clone(), save: entry.record.is_some(),
    }).collect(), limited };
    Ok((Session { entries, keys, manifest: plaintext }, listing))
}

#[tauri::command]
pub(crate) async fn choose_encrypted_backup(
    window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid, simplified_chinese: bool,
) -> Result<bool, Error> {
    let _permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    if desktop.photo_preview && desktop.workflow_audit != Some("encrypted") { return Err(Error::Unavailable); }
    *desktop.encrypted_backups.state.lock().map_err(|_| Error::Unavailable)? = Selection { token: Some(token), ..Selection::default() };
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join(external::AUDIT_DIRECTORY));
    let start = audit.clone();
    let selected = local_tools::pick(window, move |owner| folder_picker::browse_folder(owner, start.as_deref(), simplified_chinese))
        .await.map_err(|_| Error::Unavailable)?;
    let Some(path) = selected else {
        lock_encrypted_backup(desktop, token);
        return Ok(false);
    };
    let root = external::resolve_selection(&path, audit.as_deref()).map_err(|_| Error::Destination)?;
    let mut state = desktop.encrypted_backups.state.lock().map_err(|_| Error::Unavailable)?;
    if state.token != Some(token) { return Err(Error::Locked); }
    state.folder = Some(Arc::new(root));
    Ok(true)
}

#[tauri::command]
pub(crate) fn lock_encrypted_backup(desktop: State<'_, Desktop>, token: Uuid) {
    let Ok(mut state) = desktop.encrypted_backups.state.lock() else { return; };
    if state.token == Some(token) { *state = Selection::default(); }
}

#[tauri::command]
pub(crate) async fn unlock_encrypted_backup(
    desktop: State<'_, Desktop>, token: Uuid, password: String,
) -> Result<Listing, Error> {
    let password = Zeroizing::new(password);
    if password.is_empty() || password.len() > 1024 { return Err(Error::IncorrectPassword); }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let root = {
        let mut state = desktop.encrypted_backups.state.lock().map_err(|_| Error::Unavailable)?;
        if state.token != Some(token) { return Err(Error::Locked); }
        state.session = None;
        state.folder.clone().ok_or(Error::Locked)?
    };
    let (session, listing, _permit) = tauri::async_runtime::spawn_blocking(move || {
        let (session, listing) = open_snapshot(&root, password.as_bytes())?;
        Ok::<_, Error>((session, listing, permit))
    }).await.map_err(|_| Error::Unavailable)??;
    let mut state = desktop.encrypted_backups.state.lock().map_err(|_| Error::Unavailable)?;
    if state.token != Some(token) { return Err(Error::Locked); }
    state.session = Some(session);
    Ok(listing)
}

struct Plan { id: String, name: String, key: crypto::Secret, bytes: usize, digest: [u8; 20] }

impl Drop for Plan {
    fn drop(&mut self) {
        self.id.zeroize();
        self.name.zeroize();
    }
}

fn plan(state: &Selection, token: Uuid, row: usize) -> Result<(Arc<Destination>, Plan), Error> {
    if state.token != Some(token) { return Err(Error::Locked); }
    let session = state.session.as_ref().ok_or(Error::Locked)?;
    let entry = session.entries.get(row).ok_or(Error::Missing)?;
    let record = entry.record.as_ref().ok_or(Error::Unsupported)?;
    let key = session.keys.get(&record.class).ok_or(Error::Unsupported)?;
    let key = crypto::unwrap(key, &record.key)?.ok_or(Error::Damaged)?;
    let name = entry.path.rsplit('/').next().filter(|name| windows_component(name)).ok_or(Error::Unsupported)?;
    Ok((state.folder.clone().ok_or(Error::Locked)?, Plan {
        id: entry.id.clone(), name: name.into(), key, bytes: record.bytes, digest: record.digest,
    }))
}

impl EncryptedBackups {
    pub(super) fn batch_root(&self, token: Uuid) -> Result<Arc<Destination>, Error> {
        let state = self.state.lock().map_err(|_| Error::Unavailable)?;
        if state.token != Some(token) || state.session.is_none() { return Err(Error::Locked); }
        state.folder.clone().ok_or(Error::Locked)
    }

    pub(super) fn save_batch_file(&self, token: Uuid, row: usize, target: &Destination, cancelled: &impl Fn() -> bool)
        -> Result<extract::Extracted, extract::ExtractError>
    {
        use extract::ExtractError;
        let (root, plan) = {
            let state = self.state.lock().map_err(|_| ExtractError::Unavailable)?;
            plan(&state, token, row).map_err(batch::map_encrypted)?
        };
        let name = plan.name.clone();
        let bytes = read_original(&root, plan).map_err(batch::map_encrypted)?;
        extract::write_verified(target, &name, cancelled, |output| {
            extract::transfer(bytes.as_slice(), output, cancelled)
        }, |stage, final_path| {
            let state = self.state.lock().map_err(|_| ExtractError::Unavailable)?;
            if state.token != Some(token) || state.session.is_none() || cancelled() {
                return Err(ExtractError::Cancelled);
            }
            extract::publish(stage, final_path)
        })
    }
}

#[tauri::command]
pub(crate) async fn save_encrypted_backup_file(
    window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid, row: usize, simplified_chinese: bool,
) -> Result<Option<String>, Error> {
    let _permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let suggested = {
        let state = desktop.encrypted_backups.state.lock().map_err(|_| Error::Unavailable)?;
        if state.token != Some(token) { return Err(Error::Locked); }
        let entry = state.session.as_ref().and_then(|session| session.entries.get(row)).ok_or(Error::Locked)?;
        if entry.record.is_none() { return Err(Error::Unsupported); }
        entry.path.rsplit('/').next().unwrap_or("backup-file").to_owned()
    };
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit { ensure_directory(root).map_err(|_| Error::Destination)?; }
    let start = audit.clone();
    let Some(target) = local_tools::pick(window.clone(), move |owner| folder_picker::save_file(owner, start.as_deref(), simplified_chinese, &suggested))
        .await.map_err(|_| Error::Unavailable)?
    else { return Ok(None); };
    let (root, plan) = {
        let state = desktop.encrypted_backups.state.lock().map_err(|_| Error::Unavailable)?;
        plan(&state, token, row)?
    };
    use tauri::Manager;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let name = target.file_name().and_then(|name| name.to_str())
            .filter(|name| windows_component(name)).ok_or(Error::Destination)?;
        let folder = batch::approved_destination(&root, target.parent().ok_or(Error::Destination)?, audit.as_deref())
            .map_err(|_| Error::Destination)?;
        let plaintext = read_original(&root, plan)?;
        let desktop = app.state::<Desktop>();
        extract::write_verified(&folder, name, &|| false,
            |output| extract::transfer(plaintext.as_slice(), output, &|| false),
            |stage, target| {
                let state = desktop.encrypted_backups.state.lock().map_err(|_| extract::ExtractError::Unavailable)?;
                if state.token != Some(token) || state.session.is_none() {
                    return Err(extract::ExtractError::Cancelled);
                }
                extract::publish(stage, target)
            }).map_err(|error| match error {
                extract::ExtractError::Exists => Error::Exists,
                extract::ExtractError::Cancelled => Error::Locked,
                _ => Error::Destination,
            })?;
        Ok(Some(name.to_owned()))
    }).await.map_err(|_| Error::Unavailable)?
}

fn read_original(root: &Destination, plan: Plan) -> Result<Zeroizing<Vec<u8>>, Error> {
    let payload = extract::open_payload(root, &plan.id).map_err(|error| match error {
        extract::ExtractError::MissingFiles => Error::Missing,
        _ => Error::Damaged,
    })?;
    let stored = payload.file.metadata().map_err(input_error)?.len();
    if stored > (MAX_FILE + 16) as u64 || stored < plan.bytes as u64 || stored - plan.bytes as u64 > 16 {
        return Err(Error::Damaged);
    }
    let ciphertext = blob(&payload.file, stored)?;
    let mut plaintext = if ciphertext.is_empty() && plan.bytes == 0 {
        Zeroizing::new(Vec::new())
    } else { crypto::cbc(&plan.key, &ciphertext)? };
    format::check_padding(&plaintext[plan.bytes..])?;
    let actual = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, &plaintext[..plan.bytes]);
    if actual.as_ref() != plan.digest { return Err(Error::Damaged); }
    plaintext[plan.bytes..].zeroize();
    plaintext.truncate(plan.bytes);
    Ok(plaintext)
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let base = data.join(external::AUDIT_DIRECTORY);
    for (folder, manifest, damaged_file, batch) in [
        ("Synthetic-Password", include_bytes!("../../../fixtures/encrypted-backup/Manifest.db").as_slice(), false, false),
        ("Synthetic-Password-Damaged", include_bytes!("../../../fixtures/encrypted-backup/Damaged.db").as_slice(), false, false),
        ("Synthetic-Password-Bad-Payload", include_bytes!("../../../fixtures/encrypted-backup/Manifest.db").as_slice(), true, false),
        ("Synthetic-Password-Batch", include_bytes!("../../../fixtures/encrypted-backup/Batch.db").as_slice(), false, true),
    ] {
        let root = base.join(folder);
        if root.exists() { continue; }
        fs::create_dir(&root)?;
        for (name, source) in [
            ("Info.plist", include_bytes!("../../../fixtures/encrypted-backup/Info.plist").as_slice()),
            ("Status.plist", include_bytes!("../../../fixtures/encrypted-backup/Status.plist").as_slice()),
            ("Manifest.plist", include_bytes!("../../../fixtures/encrypted-backup/Manifest.plist").as_slice()),
            ("Manifest.db", manifest),
        ] { fs::write(root.join(name), source)?; }
        let payload = root.join("00");
        fs::create_dir(&payload)?;
        let mut encrypted = include_bytes!("../../../fixtures/encrypted-backup/payload.bin").to_vec();
        if damaged_file { encrypted[0] ^= 1; }
        fs::write(payload.join(format!("{:040x}", 1)), &encrypted)?;
        if batch {
            fs::write(payload.join(format!("{:040x}", 3)), include_bytes!("../../../fixtures/encrypted-backup/camera.bin"))?;
            encrypted[0] ^= 1;
            fs::write(payload.join(format!("{:040x}", 4)), encrypted)?;
        }
    }
    Ok(())
}


#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn opens_independent_fixture_only_with_its_password_and_authenticates_the_original() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let temporary = tempfile::tempdir_in(work).unwrap();
        fs::create_dir(temporary.path().join(external::AUDIT_DIRECTORY)).unwrap();
        create_fixtures(temporary.path()).unwrap();
        let base = temporary.path().join(external::AUDIT_DIRECTORY);
        let password = b"AEiOU-only-synthetic";
        let open = |name: &str| Arc::new(Destination::open(&base.join(name)).unwrap());
        let root = open("Synthetic-Password");
        assert!(matches!(open_snapshot(&root, b"not the password"), Err(Error::IncorrectPassword)));
        assert!(matches!(open_snapshot(&open("Synthetic-Password-Damaged"), password), Err(Error::Damaged)));
        let (session, listing) = open_snapshot(&root, password).unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert!(listing.entries[0].save && !listing.entries[1].save);
        let token = Uuid::new_v4();
        let state = Selection { token: Some(token), folder: Some(root), session: Some(session) };
        assert!(matches!(plan(&state, Uuid::new_v4(), 0), Err(Error::Locked)));
        let (root, chosen) = plan(&state, token, 0).unwrap();
        let bytes = read_original(&root, chosen).unwrap();
        assert_eq!(&bytes[..], b"Synthetic AEiOU original.\r\nVerified local export fixture.\r\n");
        let (_, chosen) = plan(&state, token, 0).unwrap();
        assert!(matches!(read_original(&open("Synthetic-Password-Bad-Payload"), chosen), Err(Error::Damaged)));

        let backups = EncryptedBackups::default();
        {
            let mut guard = backups.state.lock().unwrap();
            *guard = Selection {
                token: Some(token),
                folder: Some(open("Synthetic-Password")),
                session: Some(open_snapshot(&open("Synthetic-Password"), password).unwrap().0),
            };
        }
        let missing = backups.read_encrypted_sqlite(token, "CameraRollDomain", "Media/PhotoData/Photos.sqlite", 1024 * 1024, |_| Ok(()));
        assert!(matches!(missing, Err(crate::backup::content::Error::Missing)));
        let first = &listing.entries[0];
        let non_sqlite = backups.read_encrypted_sqlite(token, &first.domain, &first.path, 1024 * 1024, |_| Ok(()));
        assert!(matches!(non_sqlite, Err(crate::backup::content::Error::Damaged)));
    }
}

impl EncryptedBackups {
    pub(super) fn read_library<T>(&self, token: Uuid,
        action: impl FnOnce(&rusqlite::Connection) -> Result<T, extract::ExtractError>,
    ) -> Result<T, extract::ExtractError> {
        use extract::ExtractError;
        let mut state = self.state.lock().map_err(|_| ExtractError::Unavailable)?;
        if state.token != Some(token) { return Err(ExtractError::Cancelled); }
        let session = state.session.as_mut().ok_or(ExtractError::Cancelled)?;
        format::with_manifest(&mut session.manifest, false, |conn| Ok(action(conn))).map_err(batch::map_encrypted)?
    }

    fn plan_library(&self, token: Uuid, payload_id: &str, record: Option<&[u8]>) -> Result<(Arc<Destination>, Plan), extract::ExtractError> {
        use extract::ExtractError;
        let state = self.state.lock().map_err(|_| ExtractError::Unavailable)?;
        if state.token != Some(token) { return Err(ExtractError::Cancelled); }
        let session = state.session.as_ref().ok_or(ExtractError::Cancelled)?;
        let record = record.and_then(format::regular_record).ok_or(ExtractError::InvalidSelection)?;
        let class = session.keys.get(&record.class).ok_or(ExtractError::InvalidSelection)?;
        let key = crypto::unwrap(class, &record.key).map_err(batch::map_encrypted)?.ok_or(ExtractError::Corrupt)?;
        let root = state.folder.clone().ok_or(ExtractError::Cancelled)?;
        Ok((root, Plan { id: payload_id.to_owned(), name: String::new(), key, bytes: record.bytes, digest: record.digest }))
    }

    pub(super) fn lookup_manifest_entry(
        &self,
        token: Uuid,
        domain: &str,
        relative_path: &str,
    ) -> Result<(String, Option<Zeroizing<Vec<u8>>>), extract::ExtractError> {
        use extract::ExtractError;
        self.read_library(token, |db| {
            let mut stmt = db
                .prepare("SELECT fileID, CASE WHEN length(file)<=131072 THEN file END FROM Files WHERE flags=1 AND domain=?1 AND relativePath=?2 LIMIT 2")
                .map_err(|_| ExtractError::Corrupt)?;
            let mut rows = stmt.query([domain, relative_path]).map_err(|_| ExtractError::Corrupt)?;
            let Some(row) = rows.next().map_err(|_| ExtractError::Corrupt)? else {
                return Err(ExtractError::MissingFiles);
            };
            let id: String = row.get(0).map_err(|_| ExtractError::Corrupt)?;
            let record = row.get::<_, Option<Vec<u8>>>(1).map_err(|_| ExtractError::Corrupt)?.map(Zeroizing::new);
            if id.len() != 40
                || !id.bytes().all(|b| b.is_ascii_hexdigit())
                || rows.next().map_err(|_| ExtractError::Corrupt)?.is_some()
            {
                return Err(ExtractError::InvalidSelection);
            }
            Ok((id, record))
        })
    }

    pub(super) fn has_manifest_entry(&self, token: Uuid, domain: &str, relative_path: &str) -> Result<bool, extract::ExtractError> {
        self.read_library(token, |db| {
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM Files WHERE flags=1 AND domain=?1 AND relativePath=?2)",
                [domain, relative_path],
                |row| row.get(0),
            ).map_err(|_| extract::ExtractError::Corrupt)
        })
    }

    pub(super) fn read_encrypted_sqlite<T>(
        &self,
        token: Uuid,
        domain: &str,
        relative_path: &str,
        max_bytes: u64,
        action: impl FnOnce(&rusqlite::Connection) -> Result<T, super::content::Error>,
    ) -> Result<T, super::content::Error> {
        self.read_encrypted_snapshot_sqlite(token, domain, relative_path, max_bytes, false, action)
    }

    pub(super) fn read_encrypted_snapshot_sqlite<T>(
        &self,
        token: Uuid,
        domain: &str,
        relative_path: &str,
        max_bytes: u64,
        allow_checkpointed_wal: bool,
        action: impl FnOnce(&rusqlite::Connection) -> Result<T, super::content::Error>,
    ) -> Result<T, super::content::Error> {
        use super::content::Error as ContentError;
        let (id, record) = self.read_library(token, |db| {
            for suffix in ["-wal", "-journal", "-shm"] {
                let sidecar = format!("{relative_path}{suffix}");
                let has_sidecar: bool = db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM Files WHERE flags=1 AND domain=?1 AND relativePath=?2)",
                        [domain, sidecar.as_str()],
                        |row| row.get(0),
                    )
                    .map_err(|_| extract::ExtractError::Corrupt)?;
                if has_sidecar {
                    return Err(extract::ExtractError::InvalidSelection);
                }
            }
            let mut stmt = db
                .prepare("SELECT fileID, CASE WHEN length(file)<=131072 THEN file END FROM Files WHERE flags=1 AND domain=?1 AND relativePath=?2 LIMIT 2")
                .map_err(|_| extract::ExtractError::Corrupt)?;
            let mut rows = stmt.query([domain, relative_path]).map_err(|_| extract::ExtractError::Corrupt)?;
            let Some(row) = rows.next().map_err(|_| extract::ExtractError::Corrupt)? else {
                return Err(extract::ExtractError::MissingFiles);
            };
            let id: String = row.get(0).map_err(|_| extract::ExtractError::Corrupt)?;
            let record = row.get::<_, Option<Vec<u8>>>(1).map_err(|_| extract::ExtractError::Corrupt)?.map(Zeroizing::new);
            if id.len() != 40
                || !id.bytes().all(|b| b.is_ascii_hexdigit())
                || rows.next().map_err(|_| extract::ExtractError::Corrupt)?.is_some()
            {
                return Err(extract::ExtractError::Corrupt);
            }
            Ok((id, record))
        }).map_err(|err| match err {
            extract::ExtractError::MissingFiles => ContentError::Missing,
            extract::ExtractError::InvalidSelection => ContentError::Unsupported,
            extract::ExtractError::Corrupt => ContentError::Damaged,
            _ => ContentError::InvalidSelection,
        })?;

        let (root, plan) = self.plan_library(token, &id, record.as_deref().map(Vec::as_slice)).map_err(|err| match err {
            extract::ExtractError::InvalidSelection => ContentError::Unsupported,
            extract::ExtractError::Corrupt => ContentError::Damaged,
            _ => ContentError::InvalidSelection,
        })?;
        if plan.bytes as u64 > max_bytes {
            return Err(ContentError::TooLarge);
        }
        let file = extract::open_payload(&root, &plan.id).map_err(|err| match err {
            extract::ExtractError::MissingFiles | extract::ExtractError::Corrupt => ContentError::Damaged,
            _ => ContentError::InvalidSelection,
        })?.file;
        cipher_size(&file, plan.bytes as u64).map_err(|_| ContentError::Damaged)?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(plan.bytes));
        stream_original(&file, &plan, &mut *bytes, &|| false).map_err(|_| ContentError::Damaged)?;
        // SQLite cannot deserialize a WAL header. No sidecar was present in the manifest.
        // Normalize only the authenticated, in-memory snapshot copy before SQLite opens it.
        if allow_checkpointed_wal && bytes.starts_with(b"SQLite format 3\0") && bytes.get(18..20) == Some(&[2, 2]) {
            bytes[18..20].copy_from_slice(&[1, 1]);
        }
        format::with_manifest(&mut bytes, false, |conn| {
            let ok = conn
                .query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0))
                .is_ok_and(|res| res == "ok");
            if !ok {
                return Ok(Err(ContentError::Damaged));
            }
            Ok(action(conn))
        }).map_err(|err| match err {
            Error::Unsupported => ContentError::Unsupported,
            Error::TooLarge => ContentError::TooLarge,
            _ => ContentError::Damaged,
        })?
    }

    pub(super) fn probe_library(&self, token: Uuid, id: &str, record: Option<&[u8]>, max_bytes: u64)
        -> Result<(u64, bool), extract::ExtractError>
    {
        let (root, plan) = self.plan_library(token, id, record)?;
        let size = plan.bytes as u64;
        if size > max_bytes {
            return Ok((size, true));
        }
        let file = extract::open_payload(&root, &plan.id)?.file;
        cipher_size(&file, size)?;
        Ok((size, false))
    }

    pub(super) fn preview_library(&self, token: Uuid, id: &str, record: Option<&[u8]>, limit: u64)
        -> Result<super::library::PreviewBody, extract::ExtractError>
    {
        let (root, plan) = self.plan_library(token, id, record)?;
        let size = plan.bytes as u64;
        let file = extract::open_payload(&root, &plan.id)?.file;
        cipher_size(&file, size)?;
        if limit == 0 || size > limit { return Ok((size, None)); }
        let mut bytes = Zeroizing::new(Vec::with_capacity(size as usize));
        stream_original(&file, &plan, &mut *bytes, &|| false)?;
        Ok((size, Some(bytes)))
    }

    pub(super) fn save_library(&self, token: Uuid, id: &str, record: Option<&[u8]>, destination: &Destination, name: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), extract::ExtractError> {
        use extract::ExtractError;
        let (root, plan) = self.plan_library(token, id, record)?;
        let input = extract::open_payload(&root, &plan.id)?.file;
        extract::write_verified(destination, name, cancelled,
            |output| stream_original(&input, &plan, output, cancelled),
            |stage, target| {
                let state = self.state.lock().map_err(|_| ExtractError::Unavailable)?;
                if state.token != Some(token) || state.session.is_none() || cancelled() {
                    return Err(ExtractError::Cancelled);
                }
                extract::publish(stage, target)
            })?;
        Ok(())
    }
}

fn cipher_size(file: &File, expected: u64) -> Result<u64, extract::ExtractError> {
    let length = file.metadata()?.len();
    if length % 16 != 0 || length < expected || length - expected > 16 {
        return Err(extract::ExtractError::Corrupt);
    }
    Ok(length)
}

fn stream_original(mut source: &File, plan: &Plan, mut output: impl io::Write, cancelled: &impl Fn() -> bool)
    -> Result<(digest::Digest, u64), extract::ExtractError>
{
    use extract::ExtractError;
    const CHUNK: usize = 256 * 1024;
    let mut cipher = crypto::Cbc::new(&plan.key).map_err(batch::map_encrypted)?;
    let mut encrypted = vec![0; CHUNK];
    let mut plaintext = Zeroizing::new(vec![0; CHUNK]);
    let mut integrity = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
    let mut output_hash = digest::Context::new(&digest::SHA256);
    let mut left = plan.bytes as u64;
    let mut unread = cipher_size(source, left)?;
    while unread != 0 {
        if cancelled() { return Err(ExtractError::Cancelled); }
        let length = unread.min(CHUNK as u64) as usize;
        let amount = left.min(length as u64) as usize;
        source.read_exact(&mut encrypted[..length]).map_err(|_| ExtractError::Corrupt)?;
        cipher.decrypt(&encrypted[..length], &mut plaintext[..length]).map_err(batch::map_encrypted)?;
        if amount < length { format::check_padding(&plaintext[amount..length]).map_err(batch::map_encrypted)?; }
        let content = &plaintext[..amount];
        integrity.update(content);
        output_hash.update(content);
        output.write_all(content)?;
        left -= amount as u64;
        unread -= length as u64;
    }
    if left != 0 || integrity.finish().as_ref() != plan.digest {
        return Err(ExtractError::Corrupt);
    }
    Ok((output_hash.finish(), plan.bytes as u64))
}

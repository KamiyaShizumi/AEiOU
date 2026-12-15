// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::HashSet, fs, io::{self, Read}, path::Path, sync::Arc};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use tauri::Url;
use uuid::Uuid;

use crate::{Desktop, media_destination::Destination};
use super::{BackupInspection, extract::{self, ExtractError, Payload}, storage};

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Error { Busy, InvalidSelection, InvalidDestination, Encrypted, Missing, Damaged, Unsupported, TooLarge }

impl From<ExtractError> for Error {
    fn from(error: ExtractError) -> Self {
        match error { ExtractError::MissingFiles => Self::Missing, _ => Self::InvalidSelection }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self { Self::Unsupported }
}

pub(super) async fn with_selected<T: Send + 'static>(
    desktop: &Desktop, token: Uuid, read: impl FnOnce(&Destination) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let root = desktop.backups.external_selection.lock().map_err(|_| Error::InvalidSelection)?
        .as_ref().filter(|selected| selected.token == token)
        .map(|selected| selected.directory.clone()).ok_or(Error::InvalidSelection)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        storage::inspect_snapshot(&root.path, None).map_err(|err|
            if err == BackupInspection::Encrypted { Error::Encrypted } else { Error::InvalidSelection })?;
        read(&root)
    }).await.map_err(|_| Error::InvalidSelection)?
}

pub(super) fn database(
    root: &Destination, domain: &str, relative: &str, limit: u64,
) -> Result<(Connection, Payload), Error> {
    let id = extract::manifest_id(root, domain, relative)?.ok_or(Error::Missing)?;
    for suffix in ["-wal", "-journal", "-shm"] {
        if extract::manifest_id(root, domain, &format!("{relative}{suffix}"))?.is_some() {
            return Err(Error::Unsupported);
        }
    }
    let payload = extract::open_payload(root, &id)?;
    if payload.file.metadata().map_err(|_| Error::InvalidSelection)?.len() > limit { return Err(Error::TooLarge); }
    let mut url = Url::from_file_path(&payload.path).map_err(|_| Error::InvalidSelection)?;
    url.set_query(Some("mode=ro&immutable=1"));
    let database = Connection::open_with_flags(url.as_str(), OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    database.pragma_update(None, "trusted_schema", false)?;
    database.pragma_update(None, "query_only", true)?;
    database.pragma_update(None, "temp_store", "MEMORY")?;
    Ok((database, payload))
}

pub(super) fn open_readonly_sqlite(
    root: &Destination, domain: &str, relative: &str, limit: u64,
) -> Result<(Connection, Payload), Error> {
    open_snapshot_sqlite(root, domain, relative, limit, false)
}

pub(super) fn open_snapshot_sqlite(
    root: &Destination, domain: &str, relative: &str, limit: u64, allow_checkpointed_wal: bool,
) -> Result<(Connection, Payload), Error> {
    let id = extract::manifest_id(root, domain, relative).map_err(|_| Error::Damaged)?.ok_or(Error::Missing)?;
    for suffix in ["-wal", "-journal", "-shm"] {
        if extract::manifest_id(root, domain, &format!("{relative}{suffix}"))
            .map_err(|_| Error::Damaged)?
            .is_some()
        {
            return Err(Error::Unsupported);
        }
    }
    let mut payload = extract::open_payload(root, &id).map_err(|err| match err {
        ExtractError::MissingFiles | ExtractError::Corrupt => Error::Damaged,
        _ => Error::InvalidSelection,
    })?;
    let file_len = payload.file.metadata().map_err(|_| Error::Damaged)?.len();
    if file_len > limit { return Err(Error::TooLarge); }
    if file_len < 100 { return Err(Error::Damaged); }
    let mut header = [0u8; 100];
    payload.file.read_exact(&mut header).map_err(|_| Error::Damaged)?;
    if !header.starts_with(b"SQLite format 3\0") { return Err(Error::Damaged); }
    if header[18..20] != [1, 1] && !(allow_checkpointed_wal && header[18..20] == [2, 2]) {
        return Err(Error::Unsupported);
    }
    let raw_page = u16::from_be_bytes([header[16], header[17]]) as u64;
    let page_size = if raw_page == 1 { 65_536 } else { raw_page };
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err(Error::Damaged);
    }
    let pages = u32::from_be_bytes([header[28], header[29], header[30], header[31]]) as u64;
    let expected = pages.checked_mul(page_size).ok_or(Error::Damaged)?;
    if expected == 0 || expected > file_len { return Err(Error::Damaged); }
    let mut url = Url::from_file_path(&payload.path).map_err(|_| Error::InvalidSelection)?;
    url.set_query(Some("mode=ro&immutable=1"));
    let database = Connection::open_with_flags(url.as_str(), OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| Error::Damaged)?;
    database.pragma_update(None, "trusted_schema", false).map_err(|_| Error::Damaged)?;
    database.pragma_update(None, "query_only", true).map_err(|_| Error::Damaged)?;
    database.pragma_update(None, "temp_store", "MEMORY").map_err(|_| Error::Damaged)?;
    let integrity: String = database.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(|_| Error::Damaged)?;
    if integrity != "ok" { return Err(Error::Damaged); }
    Ok((database, payload))
}

pub(super) fn has_table(database: &Connection, table: &str) -> Result<bool, Error> {
    database.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list(?1) WHERE schema='main' AND type='table')",
        [table],
        |row| row.get(0),
    ).map_err(|_| Error::Damaged)
}

pub(super) fn table_columns(database: &Connection, table: &str) -> Result<HashSet<String>, Error> {
    let mut stmt = database.prepare("SELECT name FROM pragma_table_info(?1)").map_err(|_| Error::Damaged)?;
    let mut rows = stmt.query([table]).map_err(|_| Error::Damaged)?;
    let mut cols = HashSet::new();
    while let Some(row) = rows.next().map_err(|_| Error::Damaged)? {
        if let Ok(name) = row.get::<_, String>(0) {
            cols.insert(name);
        }
    }
    Ok(cols)
}

pub(super) fn clean_inline_text(value: Option<String>, max_chars: usize) -> String {
    value
        .as_deref()
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect()
}

pub(super) fn clean_body_text(value: Option<String>, max_chars: usize) -> String {
    value
        .as_deref()
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n')
        .take(max_chars)
        .collect()
}

pub(super) fn csv_cell(value: &str) -> String {
    let needs_neutralize = value.starts_with(['=', '+', '-', '@', '\t', '\r'])
        || value.trim_start().starts_with(['=', '+', '-', '@']);
    let neutralized = if needs_neutralize {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized
    }
}

pub(super) fn format_utc_iso(unix_ms: i64) -> String {
    let secs = unix_ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    // Howard Hinnant's civil-from-days algorithm (UTC, zero external crates).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub(super) fn plain_root(desktop: &Desktop, token: Uuid) -> Result<Arc<Destination>, Error> {
    let root = desktop.backups.external_selection.lock().map_err(|_| Error::InvalidSelection)?
        .as_ref()
        .filter(|selected| selected.token == token)
        .map(|selected| selected.directory.clone())
        .ok_or(Error::InvalidSelection)?;
    storage::inspect_snapshot(&root.path, None).map_err(|err|
        if err == BackupInspection::Encrypted { Error::Encrypted } else { Error::InvalidSelection })?;
    Ok(root)
}

pub(super) fn verify_session_active(desktop: &Desktop, token: Uuid, encrypted: bool) -> Result<(), ExtractError> {
    if encrypted {
        desktop.encrypted_backups.batch_root(token).map_err(|_| ExtractError::Cancelled)?;
        Ok(())
    } else {
        let active = desktop.backups.external_selection.lock().map_err(|_| ExtractError::Unavailable)?;
        if active.as_ref().is_some_and(|sel| sel.token == token) {
            Ok(())
        } else {
            Err(ExtractError::Cancelled)
        }
    }
}

pub(super) fn require_table(database: &Connection, table: &str) -> Result<(), Error> {
    database.query_row("SELECT 1 FROM pragma_table_list(?1) WHERE schema='main' AND type='table'",
        [table], |_| Ok(()))?;
    Ok(())
}

pub(super) fn create_fixture(
    root: &Path, folder: &str, domain: &str, relative: &str,
    fill: impl FnOnce(&Connection) -> rusqlite::Result<()>,
) -> io::Result<std::path::PathBuf> {
    let path = root.join(folder);
    if path.exists() { return Ok(path); }
    storage::create_fixture(&path, "00000000-0000000000000003", BackupInspection::Verified, relative)?;
    let manifest = Connection::open(path.join("Manifest.db")).map_err(io::Error::other)?;
    manifest.execute("UPDATE Files SET domain=?1", [domain]).map_err(io::Error::other)?;
    drop(manifest);
    let temporary = root.join(format!("{folder}.db"));
    let database = Connection::open(&temporary).map_err(io::Error::other)?;
    fill(&database).map_err(io::Error::other)?;
    drop(database);
    let payload = path.join("00").join(format!("{:040x}", 1));
    fs::remove_file(&payload)?;
    fs::rename(temporary, payload)?;
    Ok(path)
}

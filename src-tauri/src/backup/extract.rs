// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

use ring::digest::{Context, Digest, SHA1_FOR_LEGACY_USE_ONLY, SHA256};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

use crate::{Desktop, ensure_directory, media_destination::{Destination, windows_component}, platform::is_redirected_directory};
use super::{BackupInspection, staging::Stage, storage};

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ExtractError {
    Busy, Encrypted, MissingFiles, InvalidSelection, InvalidDestination, Exists, Unavailable, Cancelled, Corrupt,
}

impl From<io::Error> for ExtractError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::AlreadyExists { Self::Exists } else { Self::Unavailable }
    }
}

impl From<BackupInspection> for ExtractError {
    fn from(inspection: BackupInspection) -> Self {
        match inspection {
            BackupInspection::Encrypted => Self::Encrypted,
            BackupInspection::MissingFiles => Self::MissingFiles,
            _ => Self::InvalidSelection,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Extracted { name: String, pub(super) sha256: String }

#[tauri::command]
pub(crate) async fn extract_backup_file(
    window: WebviewWindow, desktop: State<'_, Desktop>, task_id: Uuid, domain: String, path: String,
    simplified_chinese: bool,
) -> Result<Option<Extracted>, ExtractError> {
    let synthetic = desktop.backup_audit || desktop.workflow_audit.is_some();
    if desktop.photo_preview && !synthetic { return Err(ExtractError::Unavailable); }
    if !storage::allowed_manifest_path(&domain, &path) { return Err(ExtractError::InvalidSelection); }
    let entry = desktop.backups.selected_entry(task_id).map_err(|_| ExtractError::InvalidSelection)?;
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ExtractError::Busy)?;
    let root = desktop.backups.root.clone();
    let suggested = path.rsplit('/').next().filter(|name| windows_component(name)).unwrap_or("backup-file").to_owned();
    let (source, permit) = tauri::async_runtime::spawn_blocking(move || {
        let source = open_source(&root, &entry, &domain, &path)?;
        Ok::<_, ExtractError>((source, permit))
    }).await.map_err(|_| ExtractError::Unavailable)??;

    let audit = if synthetic {
        let root = desktop.data_dir.join("synthetic-exports");
        ensure_directory(&root).map_err(|_| ExtractError::InvalidDestination)?;
        Some(root)
    } else { None };
    let start = audit.clone();
    let owner = window.clone();
    let (send, answer) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let _ = send.send(crate::folder_picker::save_file(&owner, start.as_deref(), simplified_chinese, &suggested));
    }).map_err(|_| ExtractError::Unavailable)?;
    let Some(target) = answer.await.map_err(|_| ExtractError::Unavailable)?.map_err(|_| ExtractError::Unavailable)?
        else { return Ok(None); };

    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        save(source, &target, audit.as_deref()).map(Some)
    }).await.map_err(|_| ExtractError::Unavailable)?
}

struct Source { file: File, backup_root: PathBuf, _directory: Destination }

fn open_source(root: &Path, entry: &storage::StoredBackup, domain: &str, logical: &str) -> Result<Source, ExtractError> {
    let device = storage::selected_device_directory(root, entry)?;
    storage::inspect_files(&device.path, true)?;
    let id = manifest_id(&device, domain, logical)?.ok_or(ExtractError::InvalidSelection)?;
    let Payload { file, directory, .. } = open_payload(&device, &id)?;
    Ok(Source { file, backup_root: fs::canonicalize(root)?, _directory: directory })
}

pub(super) fn manifest_id(device: &Destination, domain: &str, logical: &str) -> Result<Option<String>, ExtractError> {
    let database = device.path.join("Manifest.db");
    let _pin = storage::pin_readonly_manifest(&database)?;
    let conn = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| ExtractError::InvalidSelection)?;
    conn.pragma_update(None, "trusted_schema", false).map_err(|_| ExtractError::InvalidSelection)?;
    let mut statement = conn.prepare(
        "SELECT fileID FROM Files WHERE flags = 1 AND domain = ?1 AND relativePath = ?2 LIMIT 2",
    ).map_err(|_| ExtractError::InvalidSelection)?;
    let mut rows = statement.query([domain, logical]).map_err(|_| ExtractError::InvalidSelection)?;
    let Some(row) = rows.next().map_err(|_| ExtractError::InvalidSelection)? else { return Ok(None); };
    let id: String = row.get(0).map_err(|_| ExtractError::InvalidSelection)?;
    if id.len() != 40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
        || rows.next().map_err(|_| ExtractError::InvalidSelection)?.is_some()
    {
        return Err(ExtractError::InvalidSelection);
    }

    Ok(Some(id))
}

pub(super) fn manifest_entry(device: &Destination, domain: &str, logical: &str) -> Result<Option<(String, Option<Vec<u8>>)>, ExtractError> {
    let database = device.path.join("Manifest.db");
    let _pin = storage::pin_readonly_manifest(&database)?;
    let conn = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| ExtractError::InvalidSelection)?;
    conn.pragma_update(None, "trusted_schema", false).map_err(|_| ExtractError::InvalidSelection)?;
    conn.pragma_update(None, "query_only", true).map_err(|_| ExtractError::InvalidSelection)?;
    let mut statement = conn.prepare(
        "SELECT fileID, CASE WHEN length(file)<=131072 THEN file END FROM Files WHERE flags = 1 AND domain = ?1 AND relativePath = ?2 LIMIT 2",
    ).map_err(|_| ExtractError::InvalidSelection)?;
    let mut rows = statement.query([domain, logical]).map_err(|_| ExtractError::InvalidSelection)?;
    let Some(row) = rows.next().map_err(|_| ExtractError::InvalidSelection)? else { return Ok(None); };
    let id: String = row.get(0).map_err(|_| ExtractError::InvalidSelection)?;
    let record: Option<Vec<u8>> = row.get(1).map_err(|_| ExtractError::InvalidSelection)?;
    if id.len() != 40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
        || rows.next().map_err(|_| ExtractError::InvalidSelection)?.is_some()
    {
        return Err(ExtractError::InvalidSelection);
    }
    Ok(Some((id, record)))
}

pub(super) struct Payload { pub(super) file: File, pub(super) path: PathBuf, directory: Destination }

pub(super) fn open_payload(device: &Destination, id: &str) -> Result<Payload, ExtractError> {
    let directory = Destination::open(&device.path.join(&id[..2])).map_err(source_error)?;
    let path = directory.path.join(id);
    let metadata = fs::symlink_metadata(&path).map_err(source_error)?;
    if !metadata.is_file() || is_redirected_directory(&metadata) { return Err(ExtractError::InvalidSelection); }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(&path).map_err(source_error)?;
    let metadata = file.metadata().map_err(source_error)?;
    if !metadata.is_file() || is_redirected_directory(&metadata) { return Err(ExtractError::InvalidSelection); }
    Ok(Payload { file, path, directory })
}

fn source_error(error: io::Error) -> ExtractError {
    if error.kind() == io::ErrorKind::NotFound { ExtractError::MissingFiles } else { ExtractError::InvalidSelection }
}

fn save(source: Source, output: &Path, audit: Option<&Path>) -> Result<Extracted, ExtractError> {
    copy_verified_file(&source.file, &source.backup_root, output, audit)
}

pub(super) fn copy_verified_file(source: &File, source_root: &Path, output: &Path, audit: Option<&Path>) -> Result<Extracted, ExtractError> {
    let name = output.file_name().and_then(|name| name.to_str()).filter(|name| windows_component(name))
        .ok_or(ExtractError::InvalidDestination)?;
    let parent = output.parent().ok_or(ExtractError::InvalidDestination)?;
    let directory = Destination::open(parent).map_err(|_| ExtractError::InvalidDestination)?;
    if fs::canonicalize(&directory.path)?.starts_with(source_root) {
        return Err(ExtractError::InvalidDestination);
    }
    if let Some(root) = audit {
        let root = Destination::open(root).map_err(|_| ExtractError::InvalidDestination)?;
        if !directory.path.starts_with(&root.path) { return Err(ExtractError::InvalidDestination); }
    }
    write_verified(&directory, name, &|| false, |output| copy_source(source, output, &|| false), publish)
}

pub(super) fn copy_source(source: &File, output: &mut File, cancelled: &impl Fn() -> bool) -> Result<(Digest, u64), ExtractError> {
    copy_source_with_digest(source, output, cancelled, None)
}

pub(super) fn copy_source_with_digest(source: &File, output: &mut File, cancelled: &impl Fn() -> bool,
    expected: Option<[u8; 20]>,
) -> Result<(Digest, u64), ExtractError> {
    let before = source.metadata()?;
    let limit = before.len().checked_add(1).ok_or(ExtractError::Unavailable)?;
    let mut integrity = expected.map(|_| Context::new(&SHA1_FOR_LEGACY_USE_ONLY));
    let (hash, count) = transfer_with_digest(source.take(limit), output, cancelled, integrity.as_mut())?;
    if let (Some(digest), Some(expected)) = (integrity, expected) {
        if digest.finish().as_ref() != expected { return Err(ExtractError::Corrupt); }
    }
    let after = source.metadata()?;
    if count != before.len() || after.len() != count || before.modified()? != after.modified()? {
        return Err(ExtractError::Unavailable);
    }
    Ok((hash, count))
}

pub(super) fn write_verified(
    directory: &Destination, name: &str, cancelled: &impl Fn() -> bool,
    write: impl FnOnce(&mut File) -> Result<(Digest, u64), ExtractError>,
    commit: impl FnOnce(&Stage, &Path) -> Result<(), ExtractError>,
) -> Result<Extracted, ExtractError> {
    if cancelled() { return Err(ExtractError::Cancelled); }
    if !windows_component(name) { return Err(ExtractError::InvalidDestination); }
    let final_path = directory.path.join(name);
    match fs::symlink_metadata(&final_path) {
        Ok(_) => return Err(ExtractError::Exists),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(ExtractError::InvalidDestination),
    }

    let temporary = directory.path.join(format!(".aeiou-backup-{}.part", Uuid::new_v4()));
    let mut stage = Stage::open(&temporary)?;
    let (digest, count) = write(&mut stage.file)?;
    stage.file.sync_all()?;
    stage.file.rewind()?;
    let limit = count.checked_add(1).ok_or(ExtractError::Unavailable)?;
    let (verified, size) = transfer((&stage.file).take(limit), io::sink(), cancelled)?;
    if size != count || digest.as_ref() != verified.as_ref() { return Err(ExtractError::Unavailable); }
    if cancelled() { return Err(ExtractError::Cancelled); }
    commit(&stage, &final_path)?;
    Ok(Extracted { name: name.to_owned(), sha256: digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect() })
}

pub(super) fn publish(stage: &Stage, target: &Path) -> Result<(), ExtractError> {
    stage.publish(target).map_err(ExtractError::from)
}

pub(super) fn transfer(input: impl Read, output: impl Write, cancelled: &impl Fn() -> bool) -> Result<(Digest, u64), ExtractError> {
    transfer_with_digest(input, output, cancelled, None)
}

fn transfer_with_digest(mut input: impl Read, mut output: impl Write, cancelled: &impl Fn() -> bool,
    mut legacy: Option<&mut Context>,
) -> Result<(Digest, u64), ExtractError> {
    let mut hash = Context::new(&SHA256);
    let mut count = 0;
    let mut block = [0; 64 * 1024];
    loop {
        if cancelled() { return Err(ExtractError::Cancelled); }
        let size = input.read(&mut block)?;
        if size == 0 { break; }
        output.write_all(&block[..size])?;
        hash.update(&block[..size]);
        if let Some(legacy) = &mut legacy { legacy.update(&block[..size]); }
        count += size as u64;
    }
    Ok((hash.finish(), count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_the_requested_unencrypted_payload_to_a_new_file() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let scratch = tempfile::tempdir_in(work).unwrap();
        storage::create_inspection_fixtures(scratch.path()).unwrap();
        let root = scratch.path().join(storage::DIRECTORY);
        let entries = storage::catalog(&root);
        let find = |entry: &storage::StoredBackup| open_source(&root, entry, "HomeDomain", "Documents/synthetic-note.txt");
        assert!(matches!(find(&entries[2]), Err(ExtractError::MissingFiles)));
        assert!(matches!(find(&entries[4]), Err(ExtractError::Encrypted)));
        assert!(open_source(&root, &entries[0], "OtherDomain", "Documents/synthetic-note.txt").is_err());
        assert!(matches!(save(find(&entries[0]).unwrap(), &root.join("blocked.txt"), None),
            Err(ExtractError::InvalidDestination)));
        let output = scratch.path().join("saved-note.txt");
        let written = save(find(&entries[0]).unwrap(), &output, Some(scratch.path())).unwrap();
        assert_eq!(written.name, "saved-note.txt");
        assert_eq!(fs::read(&output).unwrap(), b"fixture");
        assert_eq!(written.sha256, "f16d05ec6b29248d2c61adb1e9263f78e4f7bace1b955014a2d17872cfe4064d");
        assert!(matches!(save(find(&entries[0]).unwrap(), &output, None), Err(ExtractError::Exists)));
        assert_eq!(fs::read(output).unwrap(), b"fixture");
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 2);
    }
}

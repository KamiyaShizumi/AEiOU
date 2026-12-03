// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use plist::Value;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::platform::is_redirected_directory;
use crate::usb::valid_identifier;

use super::{BackupError, BackupMode};

pub(super) const DIRECTORY: &str = "backups";
const METADATA: &str = "aeiou-backup.json";
const MAX_CATALOG_METADATA: u64 = 16 * 1024;
const MAX_APPLE_METADATA: u64 = 16 * 1024 * 1024;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct StoredBackup {
    pub id: Uuid,
    pub udid: String,
    pub device_model: Option<String>,
    pub mode: BackupMode,
    pub bytes_received: u64,
    pub finished_at: u64,
}

impl StoredBackup {
    fn read(directory: &Path, reference: Uuid) -> Result<Self, BackupError> {
        directory_metadata(directory)?;
        let path = directory.join(METADATA);
        let bytes = read_limited(&path, MAX_CATALOG_METADATA)?;
        let entry: Self = serde_json::from_slice(&bytes).map_err(|_| BackupError::BackupInvalid)?;
        if entry.id != reference || !valid_identifier(&entry.udid) {
            return Err(BackupError::BackupInvalid);
        }
        directory_metadata(&directory.join(&entry.udid))?;
        Ok(entry)
    }
}

pub(super) fn catalog(root: &Path) -> Vec<StoredBackup> {
    if directory_metadata(root).is_err() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root) else { return Vec::new(); };
    let mut backups: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let id = name.to_str()?.strip_prefix("backup-")?.parse().ok()?;
            StoredBackup::read(&entry.path(), id).ok()
        })
        .collect();
    backups.sort_by_key(|entry| entry.finished_at);
    backups
}

pub(super) fn create_staging(root: &Path, id: Uuid) -> Result<PathBuf, BackupError> {
    let data_dir = root.parent().ok_or(BackupError::StorageUnavailable)?;
    directory_metadata(data_dir)?;
    match fs::create_dir(root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    directory_metadata(root)?;
    let staging = root.join(format!(".incomplete-{id}"));
    fs::create_dir(&staging)?;
    directory_metadata(&staging)?;
    Ok(staging)
}

pub(super) fn stage_base(
    root: &Path,
    staging: &Path,
    entry: &StoredBackup,
    udid: &str,
    cancelled: &AtomicBool,
) -> Result<(), BackupError> {
    let directory = root.join(format!("backup-{}", entry.id));
    let stored = StoredBackup::read(&directory, entry.id)?;
    if !stored.udid.eq_ignore_ascii_case(udid) || !valid_identifier(udid) {
        return Err(BackupError::BackupInvalid);
    }
    let source = directory.join(stored.udid);
    verify(&source)?;
    copy_tree(&source, &staging.join(udid), cancelled)
}

fn copy_tree(source: &Path, destination: &Path, cancelled: &AtomicBool) -> Result<(), BackupError> {
    directory_metadata(source)?;
    fs::create_dir(destination)?;
    let mut pending = vec![(source.to_path_buf(), destination.to_path_buf())];
    while let Some((source, destination)) = pending.pop() {
        for entry in fs::read_dir(source)? {
            if cancelled.load(Ordering::Relaxed) {
                return Err(BackupError::Cancelled);
            }
            let entry = entry?;
            let from = entry.path();
            let to = destination.join(entry.file_name());
            let metadata = local_metadata(&from)?;
            if metadata.is_dir() {
                fs::create_dir(&to)?;
                pending.push((from, to));
            } else if metadata.is_file() {
                fs::copy(from, to)?;
            } else {
                return Err(BackupError::BackupInvalid);
            }
        }
    }
    Ok(())
}

pub(super) fn publish(
    root: &Path,
    staging: &Path,
    entry: &StoredBackup,
) -> Result<(), BackupError> {
    directory_metadata(root)?;
    directory_metadata(staging)?;
    let final_directory = root.join(format!("backup-{}", entry.id));
    if final_directory.try_exists()? {
        return Err(BackupError::StorageUnavailable);
    }
    let bytes = serde_json::to_vec_pretty(entry).map_err(|_| BackupError::StorageUnavailable)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(staging.join(METADATA))?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(staging, final_directory)?;
    Ok(())
}

pub(super) fn verify(device_directory: &Path) -> Result<(), BackupError> {
    directory_metadata(device_directory)?;
    let status = read_plist(&device_directory.join("Status.plist"))?;
    if status.as_dictionary().and_then(|entries| entries.get("SnapshotState"))
        .and_then(Value::as_string) != Some("finished")
    {
        return Err(BackupError::BackupInvalid);
    }
    let info = read_plist(&device_directory.join("Info.plist"))?;
    let expected = device_directory.file_name().and_then(|name| name.to_str());
    let identifier = info.as_dictionary().and_then(|entries| entries.get("Target Identifier"))
        .and_then(Value::as_string);
    if !expected.zip(identifier).is_some_and(|(expected, actual)| expected.eq_ignore_ascii_case(actual)) {
        return Err(BackupError::BackupInvalid);
    }
    let manifest = read_plist(&device_directory.join("Manifest.plist"))?;
    match manifest.as_dictionary().and_then(|entries| entries.get("IsEncrypted"))
        .and_then(Value::as_boolean)
    {
        Some(false) => {}
        Some(true) => return Err(BackupError::BackupEncrypted),
        None => return Err(BackupError::BackupInvalid),
    }
    let database = device_directory.join("Manifest.db");
    if !local_metadata(&database)?.is_file() {
        return Err(BackupError::BackupInvalid);
    }
    for sidecar in ["Manifest.db-journal", "Manifest.db-wal", "Manifest.db-shm"] {
        match fs::symlink_metadata(device_directory.join(sidecar)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(BackupError::BackupInvalid),
        }
    }
    verify_manifest(&database, device_directory).map_err(|_| BackupError::BackupInvalid)
}

fn verify_manifest(database: &Path, directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.pragma_update(None, "trusted_schema", false)?;
    let valid: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if valid != "ok" {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid manifest database").into());
    }
    let mut files = connection.prepare("SELECT fileID FROM Files WHERE flags = 1")?;
    let mut rows = files.query([])?;
    let mut checked_parents = std::collections::HashSet::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if id.len() != 40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid backup file ID").into());
        }
        let prefix = &id[..2];
        let parent = directory.join(prefix);
        if checked_parents.insert(prefix.to_owned()) {
            directory_metadata(&parent).map_err(|_| io::Error::other("Invalid backup directory"))?;
        }
        if !local_metadata(&parent.join(id))?.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Missing backup file").into());
        }
    }
    Ok(())
}

fn directory_metadata(path: &Path) -> Result<(), BackupError> {
    if !local_metadata(path)?.is_dir() {
        return Err(BackupError::StorageUnavailable);
    }
    Ok(())
}

fn local_metadata(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if is_redirected_directory(&metadata) {
        return Err(io::Error::other("Backup data cannot use filesystem redirects"));
    }
    Ok(metadata)
}

fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let metadata = local_metadata(path)?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid backup metadata"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Backup metadata too large"));
    }
    Ok(bytes)
}

fn read_plist(path: &Path) -> Result<Value, BackupError> {
    let bytes = read_limited(path, MAX_APPLE_METADATA).map_err(|_| BackupError::BackupInvalid)?;
    plist::from_bytes(&bytes).map_err(|_| BackupError::BackupInvalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_only_verified_snapshots_and_preserves_the_base() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.work");
        fs::create_dir_all(&work).unwrap();
        let temporary = tempfile::tempdir_in(work).unwrap();
        let root = temporary.path().join("backups");
        let id = Uuid::new_v4();
        let udid = "00000000-0011223344556677";
        let staging = create_staging(&root, id).ok().unwrap();
        let device = staging.join(udid);
        fs::create_dir(&device).unwrap();
        for (file, key, value) in [
            ("Status.plist", "SnapshotState", Value::from("finished")),
            ("Info.plist", "Target Identifier", Value::from(udid)),
            ("Manifest.plist", "IsEncrypted", Value::Boolean(false)),
        ] {
            let entries: plist::Dictionary = [(key.to_owned(), value)].into_iter().collect();
            plist::to_file_xml(device.join(file), &entries).unwrap();
        }
        let hash = "0000000000000000000000000000000000000001";
        let database = Connection::open(device.join("Manifest.db")).unwrap();
        database.execute("CREATE TABLE Files (fileID TEXT, flags INTEGER)", []).unwrap();
        database.execute("INSERT INTO Files VALUES (?1, 1)", [hash]).unwrap();
        drop(database);
        assert!(matches!(verify(&device), Err(BackupError::BackupInvalid)));
        assert!(catalog(&root).is_empty());
        fs::create_dir(device.join("00")).unwrap();
        fs::write(device.join("00").join(hash), b"test").unwrap();
        assert!(verify(&device).is_ok());
        let entry = StoredBackup {
            id, udid: udid.into(), device_model: None, mode: BackupMode::Full,
            bytes_received: 4, finished_at: 1,
        };
        assert!(publish(&root, &staging, &entry).is_ok());
        assert_eq!(catalog(&root).len(), 1);
        let next = create_staging(&root, Uuid::new_v4()).ok().unwrap();
        assert!(stage_base(&root, &next, &entry, udid, &AtomicBool::default()).is_ok());
        fs::write(next.join(udid).join("00").join(hash), b"updated").unwrap();
        assert_eq!(fs::read(root.join(format!("backup-{id}")).join(udid).join("00").join(hash)).unwrap(), b"test");
    }
}

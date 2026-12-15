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
use crate::media_destination::Destination;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BackupInspection { Verified, Incomplete, MissingFiles, Unverifiable, Encrypted }

impl From<io::Error> for BackupInspection {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound { Self::MissingFiles } else { Self::Unverifiable }
    }
}

impl From<rusqlite::Error> for BackupInspection {
    fn from(_: rusqlite::Error) -> Self { Self::Unverifiable }
}

pub(super) fn inspect(root: &Path, entry: &StoredBackup) -> BackupInspection {
    let result = selected_device_directory(root, entry).and_then(|device| inspect_files(&device.path, true));
    result.err().unwrap_or(BackupInspection::Verified)
}

pub(super) fn selected_device_directory(root: &Path, entry: &StoredBackup)
    -> Result<crate::media_destination::Destination, BackupInspection>
{
    let root = Destination::open(root)?;
    let backup = Destination::open(&root.path.join(format!("backup-{}", entry.id)))?;
    let bytes = read_limited(&backup.path.join(METADATA), MAX_CATALOG_METADATA)?;
    let current: StoredBackup = serde_json::from_slice(&bytes).map_err(|_| BackupInspection::Unverifiable)?;
    if current.id != entry.id || current.udid != entry.udid || !valid_identifier(&current.udid) {
        return Err(BackupInspection::Unverifiable);
    }
    Ok(Destination::open(&backup.path.join(&entry.udid))?)
}

#[derive(Serialize)]
pub(crate) struct ManifestListing {
    entries: Vec<ManifestEntry>,
    limited: bool,
}

#[derive(Serialize)]
struct ManifestEntry { domain: String, path: String, save: bool }

#[derive(Default, Deserialize)]
pub(crate) struct ManifestFilter {
    pub(super) domain: String,
    pub(super) path: String,
}

pub(super) fn browse_manifest(root: &Path, entry: &StoredBackup) -> Result<ManifestListing, BackupInspection> {
    let device = selected_device_directory(root, entry)?;
    browse_device_manifest(&device, Some(&entry.udid))
}

pub(super) fn browse_device_manifest(
    device: &Destination, expected_identifier: Option<&str>,
) -> Result<ManifestListing, BackupInspection> {
    search_device_manifest(device, expected_identifier, &ManifestFilter::default())
}

pub(super) fn search_device_manifest(
    device: &Destination, expected_identifier: Option<&str>, filter: &ManifestFilter,
) -> Result<ManifestListing, BackupInspection> {
    let domain = filter.domain.trim();
    let path = filter.path.trim();
    if [domain, path].iter().any(|value| value.chars().count() > 160 || value.chars().any(char::is_control)) {
        return Err(BackupInspection::Unverifiable);
    }
    inspect_snapshot(&device.path, expected_identifier)?;
    let _pin = inspect_database(&device.path, true)?;
    let database = device.path.join("Manifest.db");
    let connection = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.pragma_update(None, "trusted_schema", false)?;
    let mut statement = connection.prepare(
        "SELECT domain, relativePath FROM Files
         WHERE flags = 1 AND length(domain) BETWEEN 1 AND 120 AND length(relativePath) BETWEEN 1 AND 512
         AND (?1 = '' OR instr(lower(domain), lower(?1)) > 0)
         AND (?2 = '' OR instr(lower(relativePath), lower(?2)) > 0)
         LIMIT 201",
    )?;
    let mut rows = statement.query([domain, path])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        if entries.len() == 200 { return Ok(ManifestListing { entries, limited: true }); }
        let domain: String = row.get(0)?;
        let path: String = row.get(1)?;
        if allowed_manifest_path(&domain, &path) {
            let save = super::batch::name(&domain, &path).is_some();
            entries.push(ManifestEntry { domain, path, save });
        }
    }
    Ok(ManifestListing { entries, limited: false })
}

pub(super) fn allowed_manifest_path(domain: &str, path: &str) -> bool {
    (1..=120).contains(&domain.chars().count()) && (1..=512).contains(&path.chars().count())
        && !domain.chars().any(char::is_control) && !path.chars().any(char::is_control)
        && Path::new(path).components().all(|part| matches!(part, std::path::Component::Normal(_)))
}

pub(super) fn verify(device_directory: &Path) -> Result<(), BackupError> {
    directory_metadata(device_directory)?;
    inspect_files(device_directory, false).map_err(|status| match status {
        BackupInspection::Encrypted => BackupError::BackupEncrypted,
        _ => BackupError::BackupInvalid,
    })
}

pub(super) fn inspect_files(device_directory: &Path, pin_manifest: bool) -> Result<(), BackupInspection> {
    let name = device_directory.file_name().and_then(|name| name.to_str()).ok_or(BackupInspection::Unverifiable)?;
    inspect_snapshot(device_directory, Some(name))?;
    inspect_database(device_directory, pin_manifest).map(drop)
}

pub(super) fn inspect_snapshot(device_directory: &Path, expected_identifier: Option<&str>) -> Result<(), BackupInspection> {
    use BackupInspection::*;
    let status = read_plist(&device_directory.join("Status.plist"))?;
    match status.as_dictionary().and_then(|entries| entries.get("SnapshotState")).and_then(Value::as_string) {
        Some("finished") => {}
        Some("new") => return Err(Incomplete),
        _ => return Err(Unverifiable),
    }
    let info = read_plist(&device_directory.join("Info.plist"))?;
    let identifier = info.as_dictionary().and_then(|entries| entries.get("Target Identifier"))
        .and_then(Value::as_string).filter(|id| valid_identifier(id));
    if !identifier.is_some_and(|actual| expected_identifier.is_none_or(|expected| expected.eq_ignore_ascii_case(actual))) {
        return Err(Unverifiable);
    }
    let manifest = read_plist(&device_directory.join("Manifest.plist"))?;
    match manifest.as_dictionary().and_then(|entries| entries.get("IsEncrypted"))
        .and_then(Value::as_boolean)
    {
        Some(false) => Ok(()),
        Some(true) => Err(Encrypted),
        None => Err(Unverifiable),
    }
}

fn inspect_database(device_directory: &Path, pin_manifest: bool) -> Result<Option<File>, BackupInspection> {
    use BackupInspection::Unverifiable;
    let database = device_directory.join("Manifest.db");
    if !local_metadata(&database)?.is_file() { return Err(Unverifiable); }
    let manifest = pin_manifest.then(|| pin_readonly_manifest(&database)).transpose()?;
    require_no_sidecars(device_directory)?;
    verify_manifest(&database, device_directory, pin_manifest)?;
    Ok(manifest)
}

pub(super) fn require_no_sidecars(device_directory: &Path) -> Result<(), BackupInspection> {
    use BackupInspection::Unverifiable;
    for sidecar in ["Manifest.db-journal", "Manifest.db-wal", "Manifest.db-shm"] {
        match fs::symlink_metadata(device_directory.join(sidecar)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(Unverifiable),
        }
    }
    Ok(())
}

pub(super) fn pin_readonly_manifest(database: &Path) -> Result<File, BackupInspection> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options.open(database)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_redirected_directory(&metadata) { return Err(BackupInspection::Unverifiable); }
    let mut header = [0; 20];
    file.read_exact(&mut header)?;
    // SQLite can create sidecars for WAL databases even when opened read-only.
    if !header.starts_with(b"SQLite format 3\0") || header[18..20] != [1, 1] {
        return Err(BackupInspection::Unverifiable);
    }
    Ok(file)
}

fn verify_manifest(database: &Path, directory: &Path, pin_parents: bool) -> Result<(), BackupInspection> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.pragma_update(None, "trusted_schema", false)?;
    let valid: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if valid != "ok" { return Err(BackupInspection::Unverifiable); }

    let mut files = connection.prepare("SELECT fileID FROM Files WHERE flags = 1")?;
    let mut rows = files.query([])?;
    let mut checked_parents = std::collections::HashMap::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if id.len() != 40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(BackupInspection::Unverifiable);
        }
        let prefix = &id[..2];
        let parent = directory.join(prefix);
        if let std::collections::hash_map::Entry::Vacant(entry) = checked_parents.entry(prefix.to_owned()) {
            if !local_metadata(&parent)?.is_dir() { return Err(BackupInspection::Unverifiable); }
            entry.insert(pin_parents.then(|| Destination::open(&parent)).transpose()?);
        }
        if !local_metadata(&parent.join(id))?.is_file() { return Err(BackupInspection::Unverifiable); }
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
    if !local_metadata(path)?.is_file() { return Err(io::ErrorKind::InvalidData.into()); }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_redirected_directory(&metadata) || metadata.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid backup metadata"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Backup metadata too large"));
    }
    Ok(bytes)
}

fn read_plist(path: &Path) -> Result<Value, BackupInspection> {
    let bytes = read_limited(path, MAX_APPLE_METADATA)?;
    plist::from_bytes(&bytes).map_err(|_| BackupInspection::Unverifiable)
}

pub(super) fn create_inspection_fixtures(data: &Path) -> io::Result<()> {
    let root = data.join(DIRECTORY);
    match fs::create_dir(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(error),
    }
    use BackupInspection::*;
    for (index, (name, status)) in [
        ("Synthetic Complete", Verified), ("Synthetic Interrupted", Incomplete),
        ("Synthetic Missing", MissingFiles), ("Synthetic Unverifiable", Unverifiable),
        ("Synthetic Encrypted", Encrypted),
    ].into_iter().enumerate() {
        let entry = StoredBackup {
            id: Uuid::from_u128(100 + index as u128), udid: "00000000-0000000000000001".into(),
            device_model: Some(name.into()), mode: BackupMode::Full,
            bytes_received: 8, finished_at: 1_700_000_000 + index as u64,
        };
        let backup = root.join(format!("backup-{}", entry.id));
        let device = backup.join(&entry.udid);
        fs::create_dir(&backup)?;
        create_fixture(&device, &entry.udid, status, "Documents/synthetic-note.txt")?;
        fs::write(backup.join(METADATA), serde_json::to_vec(&entry).map_err(io::Error::other)?)?;
    }
    Ok(())
}

pub(super) fn create_fixture(device: &Path, identifier: &str, status: BackupInspection, relative: &str) -> io::Result<()> {
    use BackupInspection::*;
    fs::create_dir(device)?;
    for (name, key, value) in [
            ("Status.plist", "SnapshotState", Value::from(if status == Incomplete { "new" } else { "finished" })),
            ("Info.plist", "Target Identifier", Value::from(identifier)),
            ("Manifest.plist", "IsEncrypted", Value::Boolean(status == Encrypted)),
        ] {
            let fields: plist::Dictionary = [(key.to_owned(), value)].into_iter().collect();
            plist::to_file_xml(device.join(name), &fields).map_err(io::Error::other)?;
        }
        let file_id = "0000000000000000000000000000000000000001";
        if status != MissingFiles {
            fs::create_dir(device.join("00"))?;
            fs::write(device.join("00").join(file_id), b"fixture")?;
        }
        let connection = Connection::open(device.join("Manifest.db")).map_err(io::Error::other)?;
        if status != Unverifiable {
            connection.execute("CREATE TABLE Files (fileID TEXT, flags INTEGER, domain TEXT, relativePath TEXT)", [])
                .map_err(io::Error::other)?;
            connection.execute("INSERT INTO Files VALUES (?1, 1, 'HomeDomain', ?2)", [file_id, relative])
                .map_err(io::Error::other)?;
        }
        drop(connection);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_only_catalogued_snapshot_files_and_keeps_them_read_only() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let temporary = tempfile::tempdir_in(work).unwrap();
        create_inspection_fixtures(temporary.path()).unwrap();
        let root = temporary.path().join(DIRECTORY);
        let entries = catalog(&root);
        assert_eq!(entries.len(), 5);
        assert_eq!(entries.iter().map(|entry| inspect(&root, entry)).collect::<Vec<_>>(), [
            BackupInspection::Verified, BackupInspection::Incomplete,
            BackupInspection::MissingFiles, BackupInspection::Unverifiable, BackupInspection::Encrypted,
        ]);
        let selected = &entries[0];
        let listing = browse_manifest(&root, selected).unwrap();
        assert_eq!(listing.entries[0].path, "Documents/synthetic-note.txt");
        assert!(browse_manifest(&root, &entries[2]).is_err());
        let device = root.join(format!("backup-{}", selected.id)).join(&selected.udid);
        let database = device.join("Manifest.db");
        let original = fs::read(&database).unwrap();
        assert_eq!(inspect(&root, selected), BackupInspection::Verified);
        assert_eq!(fs::read(&database).unwrap(), original);

        // pymobiledevice3 v11.15.5 writes these flags before transferring any data.
        let status: plist::Dictionary = [
            ("BackupState".to_owned(), Value::from("new")),
            ("SnapshotState".to_owned(), Value::from("finished")),
        ].into_iter().collect();
        plist::to_file_binary(device.join("Status.plist"), &status).unwrap();
        let manifest = device.join("Manifest.plist");
        let valid_manifest = fs::read(&manifest).unwrap();
        fs::remove_file(&manifest).unwrap();
        assert_eq!(inspect(&root, selected), BackupInspection::MissingFiles);
        assert!(verify(&device).is_err());
        for bytes in [&b""[..], &b"unreadable plist"[..]] {
            fs::write(&manifest, bytes).unwrap();
            assert_eq!(inspect(&root, selected), BackupInspection::Unverifiable);
            assert!(verify(&device).is_err());
        }
        fs::write(&manifest, valid_manifest).unwrap();
        let missing = "0000000000000000000000000000000000000002";
        let connection = Connection::open(&database).unwrap();
        connection.execute("INSERT INTO Files (fileID, flags) VALUES (?1, 1)", [missing]).unwrap();
        drop(connection);
        assert_eq!(inspect(&root, selected), BackupInspection::MissingFiles);
        assert!(verify(&device).is_err());
        fs::write(device.join("00").join(missing), b"fixture").unwrap();
        assert_eq!(inspect(&root, selected), BackupInspection::Verified);

        let wal = Connection::open(&database).unwrap();
        assert_eq!(wal.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0)).unwrap(), "wal");
        drop(wal);
        assert_eq!(inspect(&root, selected), BackupInspection::Unverifiable);
        for name in ["Manifest.db-wal", "Manifest.db-shm", "Manifest.db-journal"] {
            assert!(!device.join(name).exists());
        }
    }

    #[test]
    fn publishes_only_verified_snapshots_and_preserves_the_base() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        // Keep room for SQLite's sidecar names when this fixture runs in a nested candidate tree.
        let temporary = tempfile::Builder::new().prefix("t").tempdir_in(work).unwrap();
        let root = temporary.path().join("b");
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
        let database_path = device.join("Manifest.db");
        let database = Connection::open(&database_path).unwrap_or_else(|error| {
            panic!("open staged SQLite fixture ({} path characters): {error}", database_path.as_os_str().len())
        });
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

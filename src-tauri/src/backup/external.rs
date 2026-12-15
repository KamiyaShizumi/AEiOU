// SPDX-License-Identifier: GPL-3.0-or-later

use std::{fs, io, path::Path, sync::Arc};

use serde::Serialize;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

use crate::{Desktop, folder_picker, media_destination::Destination};
use super::{BackupError, BackupInspection, ManifestListing, storage};

pub(super) const AUDIT_DIRECTORY: &str = "synthetic-backup-folders";

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum OpenError {
    Operation(BackupError),
    Structure(BackupInspection),
}

pub(super) struct SelectedFolder {
    pub(super) token: Uuid,
    pub(super) directory: Arc<Destination>,
    _manifest: Option<fs::File>,
}

#[derive(Serialize)]
pub(crate) struct OpenedManifest {
    token: Uuid,
    #[serde(flatten)]
    listing: ManifestListing,
}

#[tauri::command]
pub(crate) async fn open_backup_folder(
    window: WebviewWindow, desktop: State<'_, Desktop>, simplified_chinese: bool,
) -> Result<Option<OpenedManifest>, OpenError> {
    let unavailable = || OpenError::Operation(BackupError::OperationUnavailable);
    if desktop.photo_preview && desktop.workflow_audit.is_none() { return Err(unavailable()); }
    let permit = desktop.backups.inspection.clone().try_acquire_owned()
        .map_err(|_| OpenError::Operation(BackupError::TaskInProgress))?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join(AUDIT_DIRECTORY));
    let start = audit.clone();
    let owner = window.clone();
    let (send, answer) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let _ = send.send(folder_picker::browse_folder(&owner, start.as_deref(), simplified_chinese));
    }).map_err(|_| unavailable())?;
    let Some(path) = answer.await.map_err(|_| unavailable())?.map_err(|_| unavailable())?
        else { return Ok(None); };
    let backup = desktop.backups.clone();
    let opened = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        *backup.external_selection.lock().map_err(|_| unavailable())? = None;
        let directory = resolve_selection(&path, audit.as_deref()).map_err(OpenError::Structure)?;
        let listing = storage::browse_device_manifest(&directory, None).map_err(OpenError::Structure)?;
        let token = Uuid::new_v4();
        *backup.external_selection.lock().map_err(|_| unavailable())? =
            Some(SelectedFolder { token, directory: Arc::new(directory), _manifest: None });
        Ok::<_, OpenError>(OpenedManifest { token, listing })
    }).await.map_err(|_| unavailable())??;
    Ok(Some(opened))
}

#[tauri::command]
pub(crate) async fn search_backup_folder(
    desktop: State<'_, Desktop>, token: Uuid, filter: storage::ManifestFilter,
) -> Result<ManifestListing, OpenError> {
    let unavailable = || OpenError::Operation(BackupError::OperationUnavailable);
    let permit = desktop.backups.inspection.clone().try_acquire_owned()
        .map_err(|_| OpenError::Operation(BackupError::TaskInProgress))?;
    let directory = desktop.backups.external_selection.lock().map_err(|_| unavailable())?
        .as_ref().filter(|selection| selection.token == token)
        .map(|selection| selection.directory.clone()).ok_or_else(unavailable)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        storage::search_device_manifest(&directory, None, &filter).map_err(OpenError::Structure)
    }).await.map_err(|_| unavailable())?
}

#[tauri::command]
pub(crate) async fn open_plain_backup_library(
    window: WebviewWindow, desktop: State<'_, Desktop>, simplified_chinese: bool,
) -> Result<Option<Uuid>, super::extract::ExtractError> {
    use super::extract::ExtractError;
    if desktop.photo_preview && desktop.workflow_audit.is_none() { return Err(ExtractError::Unavailable); }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ExtractError::Busy)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join(AUDIT_DIRECTORY));
    let start = audit.clone();
    let Some(path) = crate::local_tools::pick(window, move |owner| folder_picker::browse_folder(owner, start.as_deref(), simplified_chinese))
        .await.map_err(|_| ExtractError::Unavailable)? else { return Ok(None); };
    let backup = desktop.backups.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let directory = resolve_selection(&path, audit.as_deref())?;
        let manifest = super::library::validate_plain(&directory)?;
        let token = Uuid::new_v4();
        *backup.external_selection.lock().map_err(|_| ExtractError::Unavailable)? =
            Some(SelectedFolder { token, directory: Arc::new(directory), _manifest: Some(manifest) });
        Ok(Some(token))
    }).await.map_err(|_| ExtractError::Unavailable)?
}

#[tauri::command]
pub(crate) fn close_plain_backup_library(desktop: State<'_, Desktop>, token: Uuid) {
    if let Ok(mut selected) = desktop.backups.external_selection.lock() {
        if selected.as_ref().is_some_and(|selection| selection.token == token) { *selected = None; }
    }
}

pub(super) fn resolve_selection(path: &Path, audit: Option<&Path>) -> Result<Destination, BackupInspection> {
    let directory = Destination::open(path)?;
    if let Some(root) = audit {
        let allowed = Destination::open(root)?;
        if directory.path == allowed.path || !directory.path.starts_with(allowed.path) {
            return Err(BackupInspection::Unverifiable);
        }
    }
    Ok(directory)
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let root = data.join(AUDIT_DIRECTORY);
    match fs::create_dir(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(error),
    }
    for (folder, status) in [
        ("Synthetic-Archive", BackupInspection::Verified),
        ("Synthetic-Missing", BackupInspection::MissingFiles),
        ("Synthetic-Encrypted", BackupInspection::Encrypted),
    ] {
        storage::create_fixture(&root.join(folder), "00000000-0000000000000002", status, "Documents/external-synthetic.txt")?;
    }
    let batch = root.join("Synthetic-Plain-Batch");
    storage::create_fixture(&batch, "00000000-0000000000000002", BackupInspection::Verified, "Documents/Synthetic-Plain.txt")?;
    {
        let database = rusqlite::Connection::open(batch.join("Manifest.db")).map_err(io::Error::other)?;
        for (index, domain, path, bytes) in [
            (2, "CameraRollDomain", "Media/DCIM/100APPLE/Synthetic-Plain-Camera.bin", b"plain camera" as &[u8]),
            (3, "HomeDomain", "Library/Synthetic-Plain-Other.bin", b"listed only" as &[u8]),
            (4, "HomeDomain", "Documents/Nested/Synthetic-Plain.txt", b"same name, distinct original" as &[u8]),
        ] {
            let id = format!("{index:040x}");
            fs::write(batch.join("00").join(&id), bytes)?;
            database.execute("INSERT INTO Files VALUES (?1, 1, ?2, ?3)", [id.as_str(), domain, path])
                .map_err(io::Error::other)?;
        }
    }
    let search = root.join("Synthetic-Search");
    storage::create_fixture(&search, "00000000-0000000000000002", BackupInspection::Verified, "Documents/external-synthetic.txt")?;
    let mut database = rusqlite::Connection::open(search.join("Manifest.db")).map_err(io::Error::other)?;
    let transaction = database.transaction().map_err(io::Error::other)?;
    for index in 2..=205 {
        let id = format!("{index:040x}");
        fs::write(search.join("00").join(&id), b"synthetic item")?;
        let (domain, path) = if index >= 204 {
            (if index == 205 { "MediaDomain" } else { "HomeDomain" }, format!("Library/synthetic inventory {index}.txt"))
        } else {
            ("HomeDomain", format!("Documents/sample-{index:03}.txt"))
        };
        transaction.execute("INSERT INTO Files VALUES (?1, 1, ?2, ?3)", [id.as_str(), domain, path.as_str()])
            .map_err(io::Error::other)?;
    }
    transaction.commit().map_err(io::Error::other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_snapshot_and_leaves_its_metadata_and_payload_unchanged() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let temporary = tempfile::tempdir_in(work).unwrap();
        create_fixtures(temporary.path()).unwrap();
        let root = temporary.path().join(AUDIT_DIRECTORY);
        let source = root.join("Synthetic-Archive");
        let snapshot = || ["Info.plist", "Status.plist", "Manifest.plist", "Manifest.db", "00/0000000000000000000000000000000000000001"]
            .map(|file| fs::read(source.join(file)).unwrap());
        let before = snapshot();
        let inspect = |path: &Path| resolve_selection(path, Some(&root)).and_then(|directory| storage::browse_device_manifest(&directory, None));
        let listed = serde_json::to_value(inspect(&source).unwrap()).unwrap();
        assert_eq!(listed["entries"][0]["path"], "Documents/external-synthetic.txt");
        assert!(matches!(inspect(&root.join("Synthetic-Missing")), Err(BackupInspection::MissingFiles)));
        assert!(matches!(inspect(&root.join("Synthetic-Encrypted")), Err(BackupInspection::Encrypted)));
        assert!(matches!(inspect(temporary.path()), Err(BackupInspection::Unverifiable)));
        assert_eq!(snapshot(), before);
    }

    #[test]
    fn filters_the_manifest_before_the_result_limit_and_matches_literals() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let temporary = tempfile::tempdir_in(work).unwrap();
        create_fixtures(temporary.path()).unwrap();
        let directory = Destination::open(&temporary.path().join(AUDIT_DIRECTORY).join("Synthetic-Search")).unwrap();
        let read = |domain: &str, path: &str| serde_json::to_value(storage::search_device_manifest(&directory, None,
            &storage::ManifestFilter { domain: domain.into(), path: path.into() }).unwrap()).unwrap();
        let initial = read("", "");
        assert_eq!(initial["limited"], true);
        assert_eq!(initial["entries"].as_array().unwrap().len(), 200);
        let filtered = read("MEDIADOMAIN", "synthetic inventory");
        let entries = filtered["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["path"], "Library/synthetic inventory 205.txt");
        assert_eq!(read("", "%")["entries"].as_array().unwrap().len(), 0);
    }
}

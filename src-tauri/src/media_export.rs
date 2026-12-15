// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant},
};
use ios_core::services::afc::{AfcClient, AfcError, AfcFileInfo, AfcStatusCode};
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow, ipc::Channel};
use tokio::{fs, io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt}, sync::Notify, time::timeout};
use uuid::Uuid;

use crate::{
    Desktop, backup::BackupError, ensure_directory,
    live_photo::{self, PairSelection},
    media_destination::{Destination, Stage, windows_component},
    photo_index::{DCIM, MediaEntry, MediaIndex, is_type, media_error, media_name, open_for_desktop, safe_segment, stat},
};

pub(crate) const CHUNK_BYTES: usize = 256 * 1024;
const AFC_WAIT: Duration = Duration::from_secs(8);
const SAFE_INTEGER: u64 = (1 << 53) - 1;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ExportError {
    Cancelled, InvalidSelection, InvalidDestination, SourceChanged, Integrity, LocalIo, CleanupFailed,
    DeviceDisconnected, DeviceLocked, TrustRequired, TaskInProgress, Unavailable, PickerUnavailable,
    PairChanged, PairTimedOut,
}

impl From<io::Error> for ExportError {
    fn from(_: io::Error) -> Self { Self::LocalIo }
}

impl From<BackupError> for ExportError {
    fn from(error: BackupError) -> Self {
        match error {
            BackupError::DeviceDisconnected | BackupError::DeviceNotFound => Self::DeviceDisconnected,
            BackupError::DeviceLocked => Self::DeviceLocked,
            BackupError::TrustRequired => Self::TrustRequired,
            BackupError::TaskInProgress => Self::TaskInProgress,
            _ => Self::Unavailable,
        }
    }
}

#[derive(Default)]
pub(crate) struct MediaExports {
    index: Mutex<Option<(String, MediaIndex)>>,
    running: Mutex<Option<(Uuid, Arc<Cancellation>)>>,
    picked_folder: Mutex<Option<PickedFolder>>,
    picker_open: AtomicBool,
}

impl MediaExports {
    pub(crate) fn forget_index(&self) { *self.index.lock().unwrap() = None; }
    pub(crate) fn remember_index(&self, device: String, index: MediaIndex) {
        *self.index.lock().unwrap() = Some((device, index));
    }

    pub(crate) fn preview_entry(&self, device: &str, scan: Uuid, entry: usize) -> Option<MediaEntry> {
        let stored = self.index.lock().unwrap();
        let (_, index) = stored.as_ref().filter(|(owner, current)| owner == device && current.scan_id == scan)?;
        index.entries.get(entry).cloned()
    }

    pub(crate) fn check_scan(&self, device: &str, scan: Uuid) -> Result<(), ExportError> {
        let stored = self.index.lock().unwrap();
        if stored.as_ref().is_some_and(|(owner, index)| owner == device && index.scan_id == scan
            && !index.entries.is_empty())
        {
            Ok(())
        } else {
            Err(ExportError::InvalidSelection)
        }
    }

    fn folder_for(&self, device: &str, id: Uuid) -> Result<PathBuf, ExportError> {
        self.picked_folder.lock().unwrap().as_ref()
            .filter(|choice| choice.device == device && choice.id == id)
            .map(|choice| choice.path.clone()).ok_or(ExportError::InvalidDestination)
    }

    fn set_folder(&self, device: String, path: PathBuf, audit: bool) -> Result<FolderChoice, ExportError> {
        let id = Uuid::new_v4();
        let display_path = if audit {
            path.file_name().ok_or(ExportError::InvalidDestination)?.to_string_lossy().into_owned()
        } else {
            path.to_string_lossy().into_owned()
        };
        *self.picked_folder.lock().unwrap() = Some(PickedFolder { id, device, path });
        Ok(FolderChoice { id, display_path })
    }

    pub(crate) fn selected(&self, device: &str, scan: Uuid, ids: &[usize]) -> Result<Vec<MediaEntry>, ExportError> {
        let stored = self.index.lock().unwrap();
        let (_, index) = stored.as_ref().filter(|(owner, index)| owner == device && index.scan_id == scan)
            .ok_or(ExportError::InvalidSelection)?;
        if ids.is_empty() || ids.len() > index.entries.len() { return Err(ExportError::InvalidSelection); }
        let mut seen = std::collections::HashSet::new();
        ids.iter().map(|&id| {
            index.entries.get(id).filter(|_| seen.insert(id)).cloned().ok_or(ExportError::InvalidSelection)
        }).collect()
    }

    fn start(&self, id: Uuid) -> Result<Task<'_>, ExportError> {
        let mut running = self.running.lock().unwrap();
        if running.is_some() { return Err(ExportError::TaskInProgress); }
        let cancellation = Arc::new(Cancellation::default());
        *running = Some((id, Arc::clone(&cancellation)));
        Ok(Task { exports: self, cancellation })
    }
}

struct PickedFolder {
    id: Uuid,
    device: String,
    path: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderChoice {
    id: Uuid,
    display_path: String,
}

struct PickerLease<'a>(&'a AtomicBool);

impl<'a> PickerLease<'a> {
    fn acquire(open: &'a AtomicBool) -> Result<Self, ExportError> {
        open.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(open)).map_err(|_| ExportError::PickerUnavailable)
    }
}

impl Drop for PickerLease<'_> {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}

fn check_picker_device(desktop: &Desktop, device: &str, scan: Uuid) -> Result<(), ExportError> {
    if desktop.photo_preview {
        if !desktop.media_audit || device != crate::media_fixture::DEVICE_ID {
            return Err(ExportError::Unavailable);
        }
    } else {
        desktop.devices.details_target(device)?;
    }
    desktop.media_exports.check_scan(device, scan)
}

fn validate_picked_folder(path: &Path, audit_root: Option<&Path>) -> Result<Destination, ExportError> {
    let target = Destination::open(path).map_err(|_| ExportError::InvalidDestination)?;
    if let Some(root) = audit_root {
        let root = Destination::open(root).map_err(|_| ExportError::InvalidDestination)?;
        if !target.path.starts_with(&root.path) { return Err(ExportError::InvalidDestination); }
    }
    Ok(target)
}

#[tauri::command]
pub(crate) async fn choose_photo_destination(
    window: WebviewWindow, desktop: State<'_, Desktop>, device_id: String, scan_id: Uuid,
    simplified_chinese: bool,
) -> Result<Option<FolderChoice>, ExportError> {
    check_picker_device(&desktop, &device_id, scan_id)?;
    let _picker = PickerLease::acquire(&desktop.media_exports.picker_open)?;
    // Audit artifacts only write beneath their separate synthetic profile.
    let audit_root = if desktop.media_audit {
        let root = desktop.data_dir.join("synthetic-exports");
        ensure_directory(&root).map_err(|_| ExportError::InvalidDestination)?;
        Some(root)
    } else {
        None
    };
    let start = audit_root.clone();
    let owner = window.clone();
    let (send, answer) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let _ = send.send(crate::folder_picker::choose(&owner, start.as_deref(), simplified_chinese));
    }).map_err(|_| ExportError::PickerUnavailable)?;
    let Some(path) = answer.await.map_err(|_| ExportError::PickerUnavailable)?
        .map_err(|_| ExportError::PickerUnavailable)?
    else { return Ok(None); };
    check_picker_device(&desktop, &device_id, scan_id)?;
    let validated = validate_picked_folder(&path, audit_root.as_deref())?;
    desktop.media_exports.set_folder(device_id, validated.path.clone(), desktop.media_audit).map(Some)
}

struct Task<'a> {
    exports: &'a MediaExports,
    cancellation: Arc<Cancellation>,
}

impl Drop for Task<'_> {
    fn drop(&mut self) { *self.exports.running.lock().unwrap() = None; }
}

#[derive(Default)]
pub(crate) struct Cancellation {
    cancelled: AtomicBool,
    wake: Notify,
}

impl Cancellation {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.wake.notify_one();
    }

    pub(crate) fn check(&self) -> Result<(), ExportError> {
        if self.cancelled.load(Ordering::Acquire) { Err(ExportError::Cancelled) } else { Ok(()) }
    }

    pub(crate) async fn wait(&self) {
        if self.check().is_ok() { self.wake.notified().await; }
    }

    pub(crate) async fn afc<T>(&self, operation: impl Future<Output = Result<T, AfcError>>) -> Result<T, ExportError> {
        tokio::select! {
            biased;
            _ = self.wait() => Err(ExportError::Cancelled),
            result = timeout(AFC_WAIT, operation) => result.map_err(|_| ExportError::Unavailable)?
                .map_err(|error| media_error(error).into())
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportRequest {
    id: Uuid,
    device_id: String,
    scan_id: Uuid,
    selected: Vec<usize>,
    destination_id: Uuid,
    pair_selection: Option<PairSelection>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase { Preparing, Transferring, Verifying, Publishing }

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    phase: Phase,
    bytes_done: u64,
    total_bytes: u64,
    files_done: usize,
    total_files: usize,
}

#[derive(Serialize)]
pub(crate) struct Summary {
    folder: String,
    files: Vec<Receipt>,
}

#[derive(Serialize)]
struct Receipt { name: String, bytes: u64, sha256: String }

#[tauri::command]
pub(crate) async fn export_device_photos(
    desktop: State<'_, Desktop>, request: ExportRequest, progress: Channel<Progress>,
) -> Result<Summary, ExportError> {
    if desktop.photo_preview && !desktop.media_audit { return Err(ExportError::Unavailable); }
    if let Some(selection) = &request.pair_selection {
        live_photo::check_count(&selection.candidates)?;
        if request.selected != selection.pair.indices() {
            return Err(ExportError::InvalidSelection);
        }
    }
    let task = desktop.media_exports.start(request.id)?;
    let cancel = &*task.cancellation;
    let selected = desktop.media_exports.selected(&request.device_id, request.scan_id, &request.selected)?;
    let path = desktop.media_exports.folder_for(&request.device_id, request.destination_id)?;
    let audit_root = desktop.media_audit.then(|| desktop.data_dir.join("synthetic-exports"));
    let destination = validate_picked_folder(&path, audit_root.as_deref())?;
    let total = selection_total(&selected)?;
    let _ = progress.send(Progress {
        phase: Phase::Preparing, bytes_done: 0, total_bytes: total, files_done: 0, total_files: selected.len(),
    });
    let _scan = tokio::select! {
        biased;
        _ = cancel.wait() => return Err(ExportError::Cancelled),
        lock = desktop.devices.lock_scan() => lock,
    };
    // Revalidate the scan after waiting for other device work.
    let selected = desktop.media_exports.selected(&request.device_id, request.scan_id, &request.selected)?;
    let mut client = tokio::select! {
        biased;
        _ = cancel.wait() => return Err(ExportError::Cancelled),
        opened = timeout(AFC_WAIT, open_for_desktop(&desktop, &request.device_id)) =>
            opened.map_err(|_| ExportError::Unavailable)??,
    };
    let pair_id = if let Some(selection) = &request.pair_selection {
        let candidates = desktop.media_exports.selected(&request.device_id, request.scan_id, &selection.candidates)?;
        Some(live_photo::confirm(&mut client, selection, &candidates, cancel).await?)
    } else { None };
    export_batch(&mut client, &destination, request.id, &selected, pair_id, cancel, |update| {
        let _ = progress.send(update);
    }).await
}

#[tauri::command]
pub(crate) fn cancel_device_photo_export(desktop: State<'_, Desktop>, id: Uuid) {
    let running = desktop.media_exports.running.lock().unwrap();
    if let Some((_, cancellation)) = running.as_ref().filter(|(owner, _)| *owner == id) {
        cancellation.cancel();
    }
}

fn selection_total(selected: &[MediaEntry]) -> Result<u64, ExportError> {
    selected.iter().try_fold(0_u64, |total, entry| {
        total.checked_add(entry.bytes).filter(|value| *value <= SAFE_INTEGER)
            .ok_or(ExportError::InvalidSelection)
    })
}

async fn export_batch<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, destination: &Destination, id: Uuid, selected: &[MediaEntry],
    pair_id: Option<Uuid>, cancel: &Cancellation, send: impl FnMut(Progress),
) -> Result<Summary, ExportError> {
    let total = selection_total(selected)?;
    cancel.check()?;
    let mut stage = Stage::new(destination, id)?;
    let result = transfer(client, &mut stage, selected, total, pair_id, cancel, send).await;
    if result.is_err() && stage.clean().is_err() { return Err(ExportError::CleanupFailed); }
    result
}

async fn transfer<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, stage: &mut Stage, selected: &[MediaEntry], total_bytes: u64,
    pair_id: Option<Uuid>, cancel: &Cancellation, mut send: impl FnMut(Progress),
) -> Result<Summary, ExportError> {
    let mut progress = Progress {
        phase: Phase::Transferring, bytes_done: 0, total_bytes, files_done: 0, total_files: selected.len(),
    };
    let mut last_update = Instant::now();
    let mut receipts = Vec::new();
    for entry in selected {
        cancel.check()?;
        if !safe_segment(&entry.folder) || !media_name(&entry.name) || !windows_component(&entry.name) {
            return Err(ExportError::InvalidSelection);
        }
        let folder = format!("{DCIM}/{}", entry.folder);
        let remote = format!("{folder}/{}", entry.name);
        let before = check_original(client, &folder, &remote, entry.bytes, cancel).await?;
        let descriptor = cancel.afc(client.open_file(&remote, AfcClient::<S>::FILE_MODE_READ_ONLY)).await?;
        let (name, file) = stage.open_original(&entry.name)?;
        let mut file = fs::File::from_std(file);
        progress.phase = Phase::Transferring;
        send(progress.clone());
        let digest = stream_afc_file(client, descriptor, &mut file, entry.bytes, cancel, |received| {
            progress.bytes_done += received;
            if last_update.elapsed() >= Duration::from_millis(120) {
                send(progress.clone());
                last_update = Instant::now();
            }
        }).await?;
        cancel.afc(client.close_file(descriptor)).await?;
        let after = check_original(client, &folder, &remote, entry.bytes, cancel).await?;
        for field in ["st_mtime", "st_ino"] {
            if before.raw.get(field) != after.raw.get(field) { return Err(ExportError::SourceChanged); }
        }
        progress.phase = Phase::Verifying;
        send(progress.clone());
        file.flush().await?;
        file.sync_all().await?;
        if digest.as_ref() != verify_local(&mut file, entry.bytes, cancel).await?.as_ref() {
            return Err(ExportError::Integrity);
        }
        if let Some(expected) = pair_id {
            cancel.check()?;
            live_photo::verify_copy(&mut file, entry.bytes, entry, expected).await?;
        }
        drop(file);
        receipts.push(Receipt {
            name, bytes: entry.bytes, sha256: digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect(),
        });
        progress.files_done += 1;
    }
    let mut manifest = fs::File::from_std(stage.create_file("EXPORT-SHA256.json")?);
    let bytes = serde_json::to_vec_pretty(&receipts).map_err(|_| ExportError::Integrity)?;
    manifest.write_all(&bytes).await?;
    manifest.flush().await?;
    manifest.sync_all().await?;
    drop(manifest);
    cancel.check()?;
    progress.phase = Phase::Publishing;
    send(progress);
    stage.commit()?;
    let folder = stage.final_path.file_name().expect("generated export folder").to_string_lossy().into_owned();
    Ok(Summary { folder, files: receipts })
}

pub(crate) async fn check_original<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, folder: &str, remote: &str, size: u64, cancel: &Cancellation,
) -> Result<AfcFileInfo, ExportError> {
    for path in [DCIM, folder] {
        if !cancel.afc(stat(client, path)).await?.is_some_and(|info| is_type(&info, "S_IFDIR")) {
            return Err(ExportError::SourceChanged);
        }
    }
    cancel.afc(stat(client, remote)).await?.filter(|info| is_type(info, "S_IFREG") && info.size == Some(size))
        .ok_or(ExportError::SourceChanged)
}

pub(crate) async fn stream_afc_file<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, descriptor: u64, file: &mut fs::File, expected: u64,
    cancel: &Cancellation, mut update: impl FnMut(u64),
) -> Result<ring::digest::Digest, ExportError> {
    let mut checksum = Context::new(&SHA256);
    let mut offset = 0;
    while offset < expected {
        let count = (expected - offset).min(CHUNK_BYTES as u64);
        let chunk = cancel.afc(client.pread(descriptor, count, offset)).await?;
        let received = chunk.len() as u64;
        if received == 0 || received > count { return Err(ExportError::Integrity); }
        file.write_all(&chunk).await?;
        checksum.update(&chunk);
        offset += received;
        update(received);
    }
    // Some devices return EOF status and others return an empty data frame.
    let extra = cancel.afc(async {
        match client.pread(descriptor, 1, offset).await {
            Ok(bytes) => Ok(!bytes.is_empty()),
            Err(AfcError::Status(AfcStatusCode::EndOfData)) => Ok(false),
            Err(error) => Err(error),
        }
    }).await?;
    if extra { return Err(ExportError::SourceChanged); }
    Ok(checksum.finish())
}

pub(crate) async fn verify_local(file: &mut fs::File, expected: u64, cancel: &Cancellation) -> Result<ring::digest::Digest, ExportError> {
    file.seek(io::SeekFrom::Start(0)).await?;
    let mut checksum = Context::new(&SHA256);
    let mut buffer = vec![0_u8; CHUNK_BYTES];
    let mut count = 0_u64;
    loop {
        cancel.check()?;
        let actual = file.read(&mut buffer).await?;
        if actual == 0 { break; }
        count += actual as u64;
        if count > expected { return Err(ExportError::Integrity); }
        checksum.update(&buffer[..actual]);
    }
    if count != expected { return Err(ExportError::Integrity); }
    Ok(checksum.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{media_fixture::{self, FILE_BYTES, Fault}, photo_index::test_index};
    use ring::digest::digest;

    fn original(folder: &str) -> MediaEntry {
        MediaEntry { folder: folder.to_owned(), name: "SAMPLE_001.MOV".to_owned(), bytes: FILE_BYTES as u64 }
    }

    #[test]
    fn binds_selection_to_the_exact_device_and_the_latest_scan() {
        let store = MediaExports::default();
        let index = test_index(vec![original("Synthetic-A")]);
        let scan = index.scan_id;
        store.remember_index("fixture-a".into(), index);
        assert!(store.selected("fixture-a", scan, &[0]).is_ok());
        for selection in [&[][..], &[0, 0], &[1]] {
            assert!(matches!(store.selected("fixture-a", scan, selection), Err(ExportError::InvalidSelection)));
        }
        assert!(matches!(store.selected("fixture-b", scan, &[0]), Err(ExportError::InvalidSelection)));
        store.forget_index();
        assert!(matches!(store.selected("fixture-a", scan, &[0]), Err(ExportError::InvalidSelection)));
    }

    #[test]
    fn folder_token_is_device_specific_and_changes_only_after_confirmation() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("First");
        let second = temp.path().join("Second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let store = MediaExports::default();
        let latest = test_index(vec![original("Synthetic-A")]);
        let scan = latest.scan_id;
        store.remember_index("fixture-a".into(), latest);
        assert!(store.check_scan("fixture-a", scan).is_ok());
        assert!(matches!(store.check_scan("fixture-b", scan), Err(ExportError::InvalidSelection)));
        let choice = store.set_folder("fixture-a".into(), first.clone(), true).unwrap();
        assert_eq!(choice.display_path, "First");
        assert_eq!(store.folder_for("fixture-a", choice.id).unwrap(), first);
        assert!(matches!(store.folder_for("fixture-b", choice.id), Err(ExportError::InvalidDestination)));
        let lease = PickerLease::acquire(&store.picker_open).unwrap();
        assert!(PickerLease::acquire(&store.picker_open).is_err());
        drop(lease);
        // Closing the dialog leaves no new folder to commit.
        assert_eq!(store.folder_for("fixture-a", choice.id).unwrap(), first);
        store.remember_index("fixture-b".into(), test_index(vec![original("Synthetic-B")]));
        assert!(matches!(store.check_scan("fixture-a", scan), Err(ExportError::InvalidSelection)));
        let replacement = store.set_folder("fixture-b".into(), second.clone(), true).unwrap();
        assert!(matches!(store.folder_for("fixture-a", choice.id), Err(ExportError::InvalidDestination)));
        assert_eq!(store.folder_for("fixture-b", replacement.id).unwrap(), second);
    }

    #[test]
    fn validates_the_chosen_path_and_confines_synthetic_exports() {
        let fixture = tempfile::tempdir().unwrap();
        let scratch = fixture.path().join("Audit");
        let chosen = scratch.join("Destination");
        let outside = fixture.path().join("Outside");
        std::fs::create_dir_all(&chosen).unwrap();
        std::fs::create_dir(&outside).unwrap();
        assert!(validate_picked_folder(&chosen, Some(&scratch)).is_ok());
        assert!(matches!(validate_picked_folder(&outside, Some(&scratch)), Err(ExportError::InvalidDestination)));
        assert!(validate_picked_folder(&outside, None).is_ok());
        assert!(matches!(validate_picked_folder(&chosen.join("Missing"), None), Err(ExportError::InvalidDestination)));
        #[cfg(windows)]
        for rejected in [r"\\server\share", r"C:\Photos\..\Reserved", r"C:\Photos\CON"] {
            assert!(matches!(validate_picked_folder(Path::new(rejected), None), Err(ExportError::InvalidDestination)));
        }
    }

    #[tokio::test]
    async fn streams_and_verifies_distinct_originals_and_preserves_existing_files() {
        let root = tempfile::tempdir().unwrap();
        let destination = Destination::open(root.path()).unwrap();
        std::fs::write(root.path().join("SAMPLE_001.MOV"), b"existing").unwrap();
        let existing = Uuid::new_v4();
        let existing_folder = root.path().join(format!("AEiOU-Photos-{existing}"));
        std::fs::create_dir(&existing_folder).unwrap();
        std::fs::write(existing_folder.join("old.txt"), b"preserved").unwrap();
        let mut updates = Vec::new();
        let result = export_batch(
            &mut media_fixture::client(Fault::None), &destination, Uuid::new_v4(),
            &[original("Synthetic-A"), original("Synthetic-B")], None, &Cancellation::default(),
            |progress| updates.push(progress),
        ).await.unwrap();
        assert_eq!(result.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(),
            ["SAMPLE_001.MOV", "SAMPLE_001-2.MOV"]);
        for (receipt, seed) in result.files.iter().zip([0, 17]) {
            let actual = std::fs::read(root.path().join(&result.folder).join(&receipt.name)).unwrap();
            assert_eq!(actual, media_fixture::payload(0, FILE_BYTES, seed));
            assert_eq!(receipt.sha256, digest(&SHA256, &actual).as_ref().iter()
                .map(|byte| format!("{byte:02x}")).collect::<String>());
        }
        assert_eq!(updates.last().unwrap().bytes_done, (2 * FILE_BYTES) as u64);
        assert!(updates.windows(2).all(|pair| pair[0].bytes_done <= pair[1].bytes_done));
        assert!(updates.iter().any(|update| matches!(update.phase, Phase::Verifying)));
        assert!(root.path().join(result.folder).join("EXPORT-SHA256.json").is_file());

        let collision = export_batch(&mut media_fixture::client(Fault::None), &destination, existing,
            &[original("Synthetic-A")], None, &Cancellation::default(), |_| {}).await;
        assert!(matches!(collision, Err(ExportError::LocalIo)));
        assert_eq!(std::fs::read(existing_folder.join("old.txt")).unwrap(), b"preserved");
        assert_eq!(std::fs::read(root.path().join("SAMPLE_001.MOV")).unwrap(), b"existing");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 3);
    }

    #[tokio::test]
    async fn cleans_partial_bytes_after_disconnect_short_read_and_cancel() {
        let root = tempfile::tempdir().unwrap();
        let destination = Destination::open(root.path()).unwrap();
        let selected = [original("Synthetic-A"), original("Synthetic-B")];
        for (fault, expected) in [(Fault::Disconnect, ExportError::DeviceDisconnected),
            (Fault::ShortRead, ExportError::Integrity), (Fault::None, ExportError::Cancelled)] {
            let cancellation = Cancellation::default();
            let result = export_batch(
                &mut media_fixture::client(fault), &destination, Uuid::new_v4(), &selected, None, &cancellation,
                |update| if matches!(update.phase, Phase::Verifying) { cancellation.cancel(); },
            ).await;
            assert_eq!(result.err(), Some(expected));
            assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
        }
    }

    #[tokio::test]
    async fn a_pair_stays_unpublished_if_a_copy_loses_its_identifier_or_disconnects() {
        let root = tempfile::tempdir().unwrap();
        let destination = Destination::open(root.path()).unwrap();
        let expected = Uuid::parse_str("dee30bce-71d1-46f4-995a-a0666b769fb3").unwrap();
        let entry = |name: &str, bytes: &[u8]| MediaEntry {
            folder: "Synthetic-Live".into(), name: name.into(), bytes: bytes.len() as u64,
        };
        let still = entry("LIVE-STILL.JPG", media_fixture::LIVE_JPEG);
        let cases = [
            (entry("LIVE-STILL.MOV", media_fixture::UNMATCHED_MOV), ExportError::PairChanged),
            (entry("OFFLINE.MOV", media_fixture::LIVE_MOV), ExportError::DeviceDisconnected),
        ];
        for (movie, error) in cases {
            let result = export_batch(
                &mut media_fixture::client(Fault::None), &destination, Uuid::new_v4(),
                &[still.clone(), movie], Some(expected), &Cancellation::default(), |_| {},
            ).await;
            assert_eq!(result.err(), Some(error));
            assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
        }
    }

    #[tokio::test]
    async fn rejects_traversal_and_changed_sizes_without_publishing() {
        let root = tempfile::tempdir().unwrap();
        let destination = Destination::open(root.path()).unwrap();
        let mut invalid = original("Synthetic-A");
        invalid.name = "../escape.mov".into();
        let result = export_batch(&mut media_fixture::client(Fault::None), &destination, Uuid::new_v4(),
            &[invalid], None, &Cancellation::default(), |_| {}).await;
        assert!(matches!(result, Err(ExportError::InvalidSelection)));
        let mut changed = original("Synthetic-A");
        changed.bytes += 1;
        let result = export_batch(&mut media_fixture::client(Fault::None), &destination, Uuid::new_v4(),
            &[changed], None, &Cancellation::default(), |_| {}).await;
        assert!(matches!(result, Err(ExportError::SourceChanged)));
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use ios_core::services::afc::{AfcClient, AfcFileInfo};
use serde::Serialize;
use tauri::{State, WebviewWindow};
use tokio::{io::{AsyncRead, AsyncWrite, AsyncWriteExt}, time::timeout};
use uuid::Uuid;

use crate::{
    Desktop, ensure_directory,
    device_files::{self, Entry},
    media_destination::{Destination, windows_component},
    media_export::{Cancellation, ExportError, stream_afc_file, verify_local},
    photo_index::{is_type, stat},
};

pub(crate) const MAX_BYTES: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stamp {
    pub(crate) bytes: u64,
    inode: Option<String>,
    modified: Option<String>,
}

impl Stamp {
    pub(crate) fn read(info: &AfcFileInfo) -> Option<Self> {
        if !is_type(info, "S_IFREG") { return None; }
        Some(Self {
            bytes: info.size?,
            inode: info.raw.get("st_ino").cloned(),
            modified: info.raw.get("st_mtime").cloned(),
        })
    }
}

#[derive(Default)]
pub(crate) struct FileSaves {
    state: Mutex<Saves>,
}

#[derive(Default)]
struct Saves {
    listing: Option<Listing>,
    running: Option<(Uuid, Arc<Cancellation>)>,
}

struct Listing {
    id: Uuid,
    device: String,
    segments: Vec<String>,
    entries: Vec<Entry>,
}

impl FileSaves {
    pub(crate) fn begin_listing(&self, id: Uuid, device: String, segments: Vec<String>) {
        let mut state = self.state.lock().unwrap();
        if let Some((_, cancel)) = &state.running { cancel.cancel(); }
        state.listing = Some(Listing { id, device, segments, entries: Vec::new() });
    }

    pub(crate) fn remember(&self, id: Uuid, entries: &[Entry]) {
        let mut state = self.state.lock().unwrap();
        if let Some(listing) = state.listing.as_mut().filter(|listing| listing.id == id) {
            listing.entries = entries.to_vec();
        }
    }
}

fn listing<'a>(state: &'a Saves, device: &str, scan: Uuid) -> Result<&'a Listing, ExportError> {
    state.listing.as_ref().filter(|list| list.id == scan && list.device == device)
        .ok_or(ExportError::InvalidSelection)
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum SaveError {
    Transfer(ExportError),
    Local(LocalSaveError),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LocalSaveError { Exists }

impl From<ExportError> for SaveError {
    fn from(error: ExportError) -> Self { Self::Transfer(error) }
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::AlreadyExists {
            Self::Local(LocalSaveError::Exists)
        } else {
            ExportError::LocalIo.into()
        }
    }
}

#[derive(Serialize)]
pub(crate) struct SavedFile { name: String, bytes: u64, sha256: String }

struct Lease<'a>(&'a FileSaves);

impl Drop for Lease<'_> {
    fn drop(&mut self) { self.0.state.lock().unwrap().running = None; }
}

#[tauri::command]
pub(crate) fn cancel_device_file_save(desktop: State<'_, Desktop>, id: Uuid) {
    let state = desktop.device_files.state.lock().unwrap();
    if let Some((_, cancel)) = state.running.as_ref().filter(|(active, _)| *active == id) {
        cancel.cancel();
    }
}

#[tauri::command]
pub(crate) async fn save_device_file(
    window: WebviewWindow, desktop: State<'_, Desktop>, device_id: String, scan_id: Uuid,
    entry_index: usize, id: Uuid, simplified_chinese: bool,
) -> Result<Option<SavedFile>, SaveError> {
    let (segments, name, stamp, cancel) = {
        let mut state = desktop.device_files.state.lock().unwrap();
        if state.running.is_some() { return Err(ExportError::TaskInProgress.into()); }
        let selection = listing(&state, &device_id, scan_id)?;
        let entry = selection.entries.get(entry_index).ok_or(ExportError::InvalidSelection)?;
        let stamp = entry.stamp.clone().filter(|stamp| stamp.bytes <= MAX_BYTES)
            .ok_or(ExportError::InvalidSelection)?;
        let selection = (selection.segments.clone(), entry.name.clone(), stamp, Arc::new(Cancellation::default()));
        state.running = Some((id, selection.3.clone()));
        selection
    };
    let _lease = Lease(&desktop.device_files);
    let synthetic = device_files::check_device(&desktop, &device_id).map_err(ExportError::from)?;
    let audit_root = if synthetic.is_some() {
        let path = desktop.data_dir.join("synthetic-exports");
        ensure_directory(&path).map_err(|_| ExportError::InvalidDestination)?;
        Some(path)
    } else { None };
    let start = audit_root.clone();
    let suggested = if windows_component(&name) { name.clone() } else { "device-file".into() };
    let owner = window.clone();
    let (send, answer) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let _ = send.send(crate::folder_picker::save_device_file(&owner, start.as_deref(), simplified_chinese, &suggested));
    }).map_err(|_| ExportError::PickerUnavailable)?;
    let Some(output) = answer.await.map_err(|_| ExportError::PickerUnavailable)?
        .map_err(|_| ExportError::PickerUnavailable)?
    else { return Ok(None); };
    cancel.check()?;

    let target = Target::new(&output, audit_root.as_deref())?;
    let _scan = tokio::select! {
        biased;
        _ = cancel.wait() => return Err(ExportError::Cancelled.into()),
        lock = desktop.devices.lock_scan() => lock,
    };
    let mut client = tokio::select! {
        biased;
        _ = cancel.wait() => return Err(ExportError::Cancelled.into()),
        opened = timeout(Duration::from_secs(8), device_files::open(&desktop, &device_id, true)) =>
            opened.map_err(|_| ExportError::Unavailable)?.map_err(ExportError::from)?,
    };
    let remote = format!("{}/{}", device_files::path(&segments).trim_end_matches('/'), name);
    check_remote(&mut client, &segments, &remote, &stamp, &cancel).await?;
    let descriptor = cancel.afc(client.open_file(&remote, AfcClient::<crate::usb::DeviceLink>::FILE_MODE_READ_ONLY)).await?;
    check_remote(&mut client, &segments, &remote, &stamp, &cancel).await?;
    let (stage, opened) = StagingFile::open(&target.directory.path)?;
    let mut file = tokio::fs::File::from_std(opened);
    let digest = stream_afc_file(&mut client, descriptor, &mut file, stamp.bytes, &cancel, |_| {}).await?;
    file.flush().await?;
    file.sync_all().await?;
    if digest.as_ref() != verify_local(&mut file, stamp.bytes, &cancel).await?.as_ref() {
        return Err(ExportError::Integrity.into());
    }
    cancel.afc(client.close_file(descriptor)).await?;
    check_remote(&mut client, &segments, &remote, &stamp, &cancel).await?;

    {
        // Publishing, invalidation and cancellation use the same lock.
        let state = desktop.device_files.state.lock().unwrap();
        cancel.check()?;
        listing(&state, &device_id, scan_id)?;
        drop(file);
        stage.publish(&target.path)?;
    }
    Ok(Some(SavedFile {
        name: target.name,
        bytes: stamp.bytes,
        sha256: digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect(),
    }))
}

async fn check_remote<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, segments: &[String], remote: &str, expected: &Stamp, cancel: &Cancellation,
) -> Result<(), ExportError> {
    for depth in 0..=segments.len() {
        let info = cancel.afc(stat(client, &device_files::path(&segments[..depth]))).await?;
        if !info.is_some_and(|info| is_type(&info, "S_IFDIR")) { return Err(ExportError::SourceChanged); }
    }
    let current = cancel.afc(stat(client, remote)).await?.as_ref().and_then(Stamp::read);
    if current.as_ref() != Some(expected) { return Err(ExportError::SourceChanged); }
    Ok(())
}

struct Target { directory: Destination, name: String, path: PathBuf }

impl Target {
    fn new(path: &Path, audit_root: Option<&Path>) -> Result<Self, SaveError> {
        let name = path.file_name().and_then(|part| part.to_str()).filter(|part| windows_component(part))
            .ok_or(ExportError::InvalidDestination)?.to_owned();
        let parent = path.parent().ok_or(ExportError::InvalidDestination)?;
        let directory = Destination::open(parent).map_err(|_| ExportError::InvalidDestination)?;
        if let Some(root) = audit_root {
            let root = Destination::open(root).map_err(|_| ExportError::InvalidDestination)?;
            if !directory.path.starts_with(&root.path) { return Err(ExportError::InvalidDestination.into()); }
        }
        let path = directory.path.join(&name);
        match fs::symlink_metadata(&path) {
            Ok(_) => Err(SaveError::Local(LocalSaveError::Exists)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self { directory, name, path }),
            Err(_) => Err(ExportError::InvalidDestination.into()),
        }
    }
}

struct StagingFile(PathBuf);

impl StagingFile {
    fn open(parent: &Path) -> io::Result<(Self, fs::File)> {
        let path = parent.join(format!(".aeiou-device-{}.part", Uuid::new_v4()));
        let mut options = OpenOptions::new();
        options.create_new(true).read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let opened = options.open(&path)?;
        Ok((Self(path), opened))
    }

    fn publish(&self, target: &Path) -> io::Result<()> {
        #[cfg(windows)]
        { crate::photo_preview::publish(&self.0, target) }
        #[cfg(not(windows))]
        { fs::hard_link(&self.0, target) }
    }
}

impl Drop for StagingFile {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_current_listing_for_the_selected_device() {
        let saves = FileSaves::default();
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        saves.begin_listing(first, "fixture-a".into(), Vec::new());
        assert!(listing(&saves.state.lock().unwrap(), "fixture-a", first).is_ok());
        assert!(listing(&saves.state.lock().unwrap(), "fixture-b", first).is_err());
        saves.begin_listing(second, "fixture-a".into(), vec!["Documents".into()]);
        assert!(listing(&saves.state.lock().unwrap(), "fixture-a", first).is_err());
    }

    #[test]
    fn publishing_refuses_a_file_created_after_destination_selection() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let sandbox = tempfile::tempdir_in(work).unwrap();
        let path = sandbox.path().join("exists.bin");
        let target = Target::new(&path, Some(sandbox.path())).unwrap();
        let (stage, opened) = StagingFile::open(&target.directory.path).unwrap();
        drop(opened);
        fs::write(&path, b"keep").unwrap();
        assert_eq!(stage.publish(&target.path).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        drop(stage);
        assert_eq!(fs::read(path).unwrap(), b"keep");
        assert_eq!(fs::read_dir(sandbox.path()).unwrap().count(), 1);
    }
}

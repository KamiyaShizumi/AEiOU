// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    sync::Mutex,
    time::UNIX_EPOCH,
};

use serde::Serialize;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

use crate::{Desktop, ensure_directory, folder_picker, media_destination::{Destination, windows_component},
    platform::is_redirected_directory, thumbnail::{self, ThumbnailError}};

const DIRECTORY_LIMIT: usize = 500;
const DEPTH_LIMIT: usize = 24;
const IMAGE_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LocalError {
    Busy, InvalidFolder, Expired, Unavailable, InvalidImage, Unsupported, DecoderUnavailable,
    TooLarge, InvalidOutput, Exists, TooMany,
}

#[derive(Default)]
pub(crate) struct Browser(Mutex<Option<OpenDirectory>>);

struct SelectedRoot { token: Uuid, name: String, directory: Destination }

struct OpenDirectory { root: SelectedRoot, listing: DirectoryListing }

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DirectoryListing {
    token: Uuid,
    report_id: Uuid,
    root_name: String,
    #[serde(skip)]
    segments: Vec<String>,
    entries: Vec<Entry>,
    limited: bool,
    skipped: bool,
}

#[derive(Clone, Serialize)]
struct Entry { name: String, folder: bool, bytes: Option<u64>, modified: Option<u64> }

#[tauri::command]
pub(crate) async fn choose_local_directory(
    window: WebviewWindow, desktop: State<'_, Desktop>, simplified_chinese: bool,
) -> Result<Option<DirectoryListing>, LocalError> {
    let _permit = slot(&desktop)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-files"));
    let start = audit.clone();
    let Some(path) = pick(window, move |owner| folder_picker::browse_folder(owner, start.as_deref(), simplified_chinese)).await?
        else { return Ok(None); };
    let (root, listing) = tauri::async_runtime::spawn_blocking(move || {
        let directory = approved_directory(&path, audit.as_deref())?;
        let name = directory.path.file_name().unwrap_or(directory.path.as_os_str()).to_string_lossy().into_owned();
        let root = SelectedRoot { token: Uuid::new_v4(), name, directory };
        let listing = list(&root, &[])?;
        Ok::<_, LocalError>((root, listing))
    }).await.map_err(|_| LocalError::Unavailable)??;
    *desktop.local_browser.0.lock().map_err(|_| LocalError::Unavailable)? =
        Some(OpenDirectory { root, listing: listing.clone() });
    Ok(Some(listing))
}

#[tauri::command]
pub(crate) async fn browse_local_directory(
    window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid, segments: Vec<String>,
) -> Result<DirectoryListing, LocalError> {
    use tauri::Manager;
    let permit = slot(&desktop)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let mut current = desktop.local_browser.0.lock().map_err(|_| LocalError::Unavailable)?;
        let open = current.as_mut().filter(|open| open.root.token == token).ok_or(LocalError::Expired)?;
        let listing = list(&open.root, &segments)?;
        open.listing = listing.clone();
        Ok(listing)
    }).await.map_err(|_| LocalError::Unavailable)?
}

fn list(root: &SelectedRoot, segments: &[String]) -> Result<DirectoryListing, LocalError> {
    if segments.len() > DEPTH_LIMIT || !segments.iter().all(|name| windows_component(name)) {
        return Err(LocalError::InvalidFolder);
    }
    let mut path = root.directory.path.clone();
    for name in segments { path.push(name); }
    let directory = Destination::open(&path).map_err(|_| LocalError::InvalidFolder)?;
    let mut listing = DirectoryListing {
        token: root.token, report_id: Uuid::new_v4(), root_name: root.name.clone(), segments: segments.to_vec(),
        entries: Vec::new(), limited: false, skipped: false,
    };
    for (index, result) in fs::read_dir(&directory.path).map_err(|_| LocalError::InvalidFolder)?.enumerate() {
        if index == DIRECTORY_LIMIT { listing.limited = true; break; }
        let entry = result.and_then(|entry| {
            let metadata = fs::symlink_metadata(entry.path())?;
            let name = entry.file_name().into_string().map_err(|_| io::ErrorKind::InvalidData)?;
            if !windows_component(&name) || is_redirected_directory(&metadata)
                || !(metadata.is_dir() || metadata.is_file())
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(Entry {
                name, folder: metadata.is_dir(), bytes: metadata.is_file().then(|| metadata.len()),
                modified: metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs()),
            })
        });
        match entry {
            Ok(entry) => listing.entries.push(entry),
            Err(_) => listing.skipped = true,
        }
    }
    listing.entries.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_lowercase()));
    Ok(listing)
}

pub(crate) fn slot(desktop: &Desktop) -> Result<tokio::sync::OwnedSemaphorePermit, LocalError> {
    if desktop.photo_preview && desktop.workflow_audit.is_none() { return Err(LocalError::Unavailable); }
    desktop.toolbox_slot.clone().try_acquire_owned().map_err(|_| LocalError::Busy)
}

pub(crate) async fn pick<T: Send + 'static>(
    window: WebviewWindow, picker: impl FnOnce(&WebviewWindow) -> io::Result<Option<T>> + Send + 'static,
) -> Result<Option<T>, LocalError> {
    let owner = window.clone();
    let (send, answer) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || { let _ = send.send(picker(&owner)); }).map_err(|_| LocalError::Unavailable)?;
    answer.await.map_err(|_| LocalError::Unavailable)?.map_err(|error| {
        if error.kind() == io::ErrorKind::InvalidInput { LocalError::TooMany } else { LocalError::Unavailable }
    })
}

fn approved_directory(path: &Path, audit: Option<&Path>) -> Result<Destination, LocalError> {
    let directory = Destination::open(path).map_err(|_| LocalError::InvalidFolder)?;
    if let Some(audit) = audit {
        let allowed = Destination::open(audit).map_err(|_| LocalError::InvalidFolder)?;
        if !directory.path.starts_with(allowed.path) { return Err(LocalError::InvalidFolder); }
    }
    Ok(directory)
}

#[derive(Serialize)]
pub(crate) struct SavedDirectoryReport { name: String, entries: usize, partial: bool }

#[tauri::command]
pub(crate) async fn export_local_directory_report(
    window: WebviewWindow, desktop: State<'_, Desktop>, report_id: Uuid, simplified_chinese: bool,
) -> Result<Option<SavedDirectoryReport>, LocalError> {
    let _permit = slot(&desktop)?;
    let listing = desktop.local_browser.0.lock().map_err(|_| LocalError::Unavailable)?
        .as_ref().map(|open| &open.listing).filter(|listing| listing.report_id == report_id)
        .cloned().ok_or(LocalError::Expired)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(folder) = &audit { ensure_directory(folder).map_err(|_| LocalError::InvalidOutput)?; }
    let start = audit.clone();
    let Some(output) = pick(window, move |owner| folder_picker::save_directory_report(owner, start.as_deref(), simplified_chinese)).await?
        else { return Ok(None); };
    tauri::async_runtime::spawn_blocking(move || {
        let report = serialize_report(&listing)?;
        let name = save_new_file(&output, audit.as_deref(), "json", &report)?;
        Ok(Some(SavedDirectoryReport { name, entries: listing.entries.len(), partial: listing.limited || listing.skipped }))
    }).await.map_err(|_| LocalError::Unavailable)?
}

fn serialize_report(listing: &DirectoryListing) -> Result<Vec<u8>, LocalError> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Report<'a> {
        schema_version: u32,
        selected_root_name: Option<&'a str>,
        relative_directory: &'a [String],
        recursive: bool,
        entry_limit: usize,
        truncated: bool,
        skipped_entries: bool,
        entries: Vec<ReportEntry<'a>>,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct ReportEntry<'a> { name: &'a str, kind: &'static str, bytes: Option<u64>, modified_unix_seconds: Option<u64> }

    let entries = listing.entries.iter().map(|entry| ReportEntry {
        name: &entry.name, kind: if entry.folder { "directory" } else { "file" },
        bytes: entry.bytes, modified_unix_seconds: entry.modified,
    }).collect();
    let report = Report {
        schema_version: 1,
        selected_root_name: windows_component(&listing.root_name).then_some(&listing.root_name),
        relative_directory: &listing.segments,
        recursive: false, entry_limit: DIRECTORY_LIMIT, truncated: listing.limited,
        skipped_entries: listing.skipped, entries,
    };
    let mut json = serde_json::to_vec_pretty(&report).map_err(|_| LocalError::Unavailable)?;
    json.push(b'\n');
    Ok(json)
}

#[derive(Serialize)]
pub(crate) struct Converted { name: String, width: u32, height: u32 }

#[tauri::command]
pub(crate) async fn convert_local_heic(
    window: WebviewWindow, desktop: State<'_, Desktop>, simplified_chinese: bool,
) -> Result<Option<Converted>, LocalError> {
    let _permit = slot(&desktop)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-images"));
    let start = audit.clone();
    let Some(path) = pick(window.clone(), move |owner| folder_picker::open_heic(owner, start.as_deref(), simplified_chinese)).await?
        else { return Ok(None); };
    let (name, width, height, png) = tauri::async_runtime::spawn_blocking(move || {
        decode_heic(&path, audit.as_deref())
    }).await.map_err(|_| LocalError::Unavailable)??;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(folder) = &audit { ensure_directory(folder).map_err(|_| LocalError::InvalidOutput)?; }
    let start = audit.clone();
    let Some(output) = pick(window, move |owner| folder_picker::save_png(owner, start.as_deref(), simplified_chinese, &name)).await?
        else { return Ok(None); };
    tauri::async_runtime::spawn_blocking(move || {
        let name = save_new_file(&output, audit.as_deref(), "png", &png)?;
        Ok(Some(Converted { name, width, height }))
    }).await.map_err(|_| LocalError::Unavailable)?
}

const BATCH_LIMIT: usize = 12;

#[derive(Serialize)]
pub(crate) struct BatchResult {
    source: String,
    converted: Option<Converted>,
    error: Option<LocalError>,
}

#[tauri::command]
pub(crate) async fn convert_local_heic_batch(
    window: WebviewWindow, desktop: State<'_, Desktop>, simplified_chinese: bool,
) -> Result<Option<Vec<BatchResult>>, LocalError> {
    let _permit = slot(&desktop)?;
    let audit_input = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-images"));
    let start = audit_input.clone();
    let Some(paths) = pick(window.clone(), move |owner| {
        folder_picker::open_heic_batch(owner, start.as_deref(), simplified_chinese, BATCH_LIMIT)
    }).await? else { return Ok(None); };
    let audit_output = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit_output { ensure_directory(root).map_err(|_| LocalError::InvalidOutput)?; }
    let start = audit_output.clone();
    let Some(folder) = pick(window, move |owner| folder_picker::choose(owner, start.as_deref(), simplified_chinese)).await?
        else { return Ok(None); };
    tauri::async_runtime::spawn_blocking(move || {
        let destination = approved_directory(&folder, audit_output.as_deref()).map_err(|_| LocalError::InvalidOutput)?;
        let results = paths.into_iter().map(|path| {
            let source = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let result = decode_heic(&path, audit_input.as_deref()).and_then(|(name, width, height, png)| {
                let name = save_new_file(&destination.path.join(name), audit_output.as_deref(), "png", &png)?;
                Ok(Converted { name, width, height })
            });
            let (converted, error) = match result {
                Ok(image) => (Some(image), None),
                Err(error) => (None, Some(error)),
            };
            BatchResult { source, converted, error }
        }).collect();
        Ok(Some(results))
    }).await.map_err(|_| LocalError::Unavailable)?
}

fn decode_heic(path: &Path, audit: Option<&Path>) -> Result<(String, u32, u32, Vec<u8>), LocalError> {
    let (name, input) = read_heic(path, audit)?;
    let (width, height, png) = thumbnail::convert_heic(&input).map_err(|error| match error {
        ThumbnailError::DecoderUnavailable => LocalError::DecoderUnavailable,
        ThumbnailError::Unsupported => LocalError::Unsupported,
        ThumbnailError::TooLarge => LocalError::TooLarge,
        _ => LocalError::InvalidImage,
    })?;
    Ok((name, width, height, png))
}

fn read_heic(path: &Path, audit: Option<&Path>) -> Result<(String, Vec<u8>), LocalError> {
    let name = path.file_name().and_then(|name| name.to_str()).filter(|name| windows_component(name))
        .ok_or(LocalError::InvalidImage)?;
    if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("heic")) {
        return Err(LocalError::Unsupported);
    }
    let directory = approved_directory(path.parent().ok_or(LocalError::InvalidFolder)?, audit)?;
    let path = directory.path.join(name);
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let metadata = fs::symlink_metadata(&path).map_err(|_| LocalError::InvalidImage)?;
    if !metadata.is_file() || is_redirected_directory(&metadata) { return Err(LocalError::InvalidImage); }
    let file = options.open(&path).map_err(|_| LocalError::InvalidImage)?;
    let metadata = file.metadata().map_err(|_| LocalError::InvalidImage)?;
    if !metadata.is_file() || is_redirected_directory(&metadata) { return Err(LocalError::InvalidImage); }
    if metadata.len() > IMAGE_LIMIT { return Err(LocalError::TooLarge); }
    let mut input = Vec::with_capacity(metadata.len() as usize);
    file.take(IMAGE_LIMIT + 1).read_to_end(&mut input).map_err(|_| LocalError::InvalidImage)?;
    if input.len() as u64 != metadata.len() { return Err(LocalError::InvalidImage); }
    let stem = name.rsplit_once('.').ok_or(LocalError::InvalidImage)?.0;
    Ok((format!("{stem}.png"), input))
}

pub(crate) fn save_new_file(output: &Path, audit: Option<&Path>, suffix: &str, bytes: &[u8]) -> Result<String, LocalError> {
    if !output.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case(suffix)) {
        return Err(LocalError::InvalidOutput);
    }
    write_selected_file(output, audit, bytes)
}

pub(crate) fn write_selected_file(output: &Path, audit: Option<&Path>, bytes: &[u8]) -> Result<String, LocalError> {
    let name = output.file_name().and_then(|name| name.to_str()).filter(|name| windows_component(name))
        .ok_or(LocalError::InvalidOutput)?;
    let directory = approved_directory(output.parent().ok_or(LocalError::InvalidOutput)?, audit)
        .map_err(|_| LocalError::InvalidOutput)?;
    let target = directory.path.join(name);
    match fs::symlink_metadata(&target) {
        Ok(_) => return Err(LocalError::Exists),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(LocalError::InvalidOutput),
    }
    let pending = directory.path.join(format!(".aeiou-save-{}.part", Uuid::new_v4()));
    let mut file = OpenOptions::new().create_new(true).write(true).open(&pending).map_err(|_| LocalError::InvalidOutput)?;
    let write = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = write.and_then(|()| crate::photo_preview::publish(&pending, &target));
    if result.is_err() { let _ = fs::remove_file(&pending); }
    result.map_err(|err| if err.kind() == io::ErrorKind::AlreadyExists { LocalError::Exists } else { LocalError::InvalidOutput })?;
    Ok(name.to_string())
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let images = data.join("synthetic-images");
    ensure_directory(&images)?;
    let images = Destination::open(&images)?;
    for (name, bytes) in [
        ("Synthetic-Rotated.heic", include_bytes!("../fixtures/synthetic-rotated.heic").as_slice()),
        ("Synthetic-Invalid.heic", b"not a HEIC".as_slice()),
        ("Synthetic-Second.heic", include_bytes!("../fixtures/synthetic-rotated.heic").as_slice()),
    ] {
        match File::options().create_new(true).write(true).open(images.path.join(name)) {
            Ok(mut file) => file.write_all(bytes)?,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_serializes_visible_metadata_without_session_ids_or_absolute_paths() {
        let listing = DirectoryListing {
            token: Uuid::new_v4(), report_id: Uuid::new_v4(), root_name: "C:\\".into(),
            segments: vec!["合成".into()], limited: true, skipped: true,
            entries: vec![Entry { name: "样本.txt".into(), folder: false, bytes: Some(0), modified: None }],
        };
        let bytes = serialize_report(&listing).unwrap();
        let rendered = std::str::from_utf8(&bytes).unwrap();
        assert!(rendered.contains("样本.txt"));
        assert!(!rendered.contains("C:\\"));
        assert!(!rendered.contains(&listing.token.to_string()));
        assert!(!rendered.contains(&listing.report_id.to_string()));
        let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(report["schemaVersion"], 1);
        assert!(report["selectedRootName"].is_null());
        assert_eq!(report["relativeDirectory"][0], "合成");
        assert_eq!(report["truncated"], true);
        assert_eq!(report["skippedEntries"], true);
        assert_eq!(report["entries"][0]["bytes"], 0);
        assert!(report["entries"][0]["modifiedUnixSeconds"].is_null());
    }

    #[test]
    fn lists_only_the_selected_directory_and_rejects_invalid_steps() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let scratch = tempfile::tempdir_in(&work).unwrap();
        let selected = scratch.path().join("selected");
        fs::create_dir(&selected).unwrap();
        fs::create_dir(selected.join("sub")).unwrap();
        fs::write(selected.join("sample.txt"), b"fixture").unwrap();
        fs::write(scratch.path().join("outside.txt"), b"not selected").unwrap();
        let root = SelectedRoot { token: Uuid::new_v4(), name: "selected".into(), directory: Destination::open(&selected).unwrap() };
        let listing = list(&root, &[]).unwrap();
        assert_eq!(listing.entries.iter().map(|entry| (entry.name.as_str(), entry.bytes)).collect::<Vec<_>>(),
            [("sub", None), ("sample.txt", Some(7))]);
        assert!(list(&root, &["sub".to_string()]).unwrap().entries.is_empty());
        for name in ["..", r"sub\..", "sample.txt:stream", "missing"] {
            assert!(matches!(list(&root, &[name.to_string()]), Err(LocalError::InvalidFolder)));
        }
        assert_eq!(fs::read(selected.join("sample.txt")).unwrap(), b"fixture");
    }

    #[test]
    fn leaves_the_existing_output_and_blocks_an_outside_destination() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let scratch = tempfile::tempdir_in(&work).unwrap();
        let approved = scratch.path().join("approved");
        fs::create_dir(&approved).unwrap();
        let target = approved.join("new.png");
        // These are staged bytes. The Windows end-to-end test validates the actual PNG.
        assert_eq!(save_new_file(&target, Some(&approved), "png", b"first").unwrap(), "new.png");
        assert_eq!(save_new_file(&target, Some(&approved), "png", b"second"), Err(LocalError::Exists));
        assert_eq!(save_new_file(&scratch.path().join("outside.png"), Some(&approved), "png", b"third"), Err(LocalError::InvalidOutput));
        assert_eq!(fs::read(&target).unwrap(), b"first");
        assert_eq!(fs::read_dir(&approved).unwrap().count(), 1);
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
};

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};
use uuid::Uuid;

use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::{Destination, windows_component}};
use super::{encrypted, extract::{self, ExtractError, Extracted}, storage};

const MAX_SELECTION: usize = 20;

#[derive(Default)]
pub(crate) struct Batches(Mutex<Option<(Uuid, Arc<AtomicBool>)>>);

pub(super) struct Running<'a>(&'a Batches, Uuid);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.0.lock() {
            if active.as_ref().is_some_and(|(id, _)| *id == self.1) { *active = None; }
        }
    }
}

impl Batches {
    pub(super) fn begin(&self, operation: Uuid) -> Result<(Arc<AtomicBool>, Running<'_>), ExtractError> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut active = self.0.lock().map_err(|_| ExtractError::Unavailable)?;
        if active.is_some() { return Err(ExtractError::Busy); }
        *active = Some((operation, stop.clone()));
        Ok((stop, Running(self, operation)))
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Selection {
    Plain { entries: Vec<LogicalFile> },
    Encrypted { rows: Vec<usize> },
}

#[derive(Deserialize, Hash, PartialEq, Eq)]
pub(crate) struct LogicalFile { domain: String, path: String }

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    Saved { file: Extracted },
    Failed { error: ExtractError },
    Cancelled,
}

#[derive(Serialize)]
pub(crate) struct BatchResult { items: Vec<Outcome> }

pub(super) fn name<'a>(domain: &str, path: &'a str) -> Option<&'a str> {
    if !storage::allowed_manifest_path(domain, path) { return None; }
    let prefix = match domain {
        "HomeDomain" => "Documents/",
        "CameraRollDomain" => "Media/DCIM/",
        _ => return None,
    };
    let relative = path.strip_prefix(prefix)?;
    if !relative.split('/').all(|part| windows_component(part) && !part.starts_with('.')) {
        return None;
    }
    relative.rsplit('/').next()
}

#[tauri::command]
pub(crate) fn cancel_backup_batch(desktop: State<'_, Desktop>, operation: Uuid) {
    if let Ok(active) = desktop.backup_batches.0.lock() {
        if let Some((_, cancel)) = active.as_ref().filter(|(id, _)| *id == operation) {
            cancel.store(true, Ordering::Release);
        }
    }
}

#[tauri::command]
pub(crate) async fn export_backup_batch(
    window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid, operation: Uuid,
    selection: Selection, simplified_chinese: bool,
) -> Result<Option<BatchResult>, ExtractError> {
    if desktop.photo_preview && desktop.workflow_audit != Some("encrypted") {
        return Err(ExtractError::Unavailable);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ExtractError::Busy)?;
    let count = match &selection {
        Selection::Plain { entries } => validate_selection(entries)?,
        Selection::Encrypted { rows } => validate_selection(rows)?,
    };
    let source = match &selection {
        Selection::Plain { .. } => desktop.backups.external_selection.lock().map_err(|_| ExtractError::Unavailable)?
            .as_ref().filter(|active| active.token == token)
            .map(|active| active.directory.clone()).ok_or(ExtractError::InvalidSelection)?,
        Selection::Encrypted { .. } => desktop.encrypted_backups.batch_root(token).map_err(map_encrypted)?,
    };
    let (stop, _running) = desktop.backup_batches.begin(operation)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(path) = &audit { ensure_directory(path).map_err(|_| ExtractError::InvalidDestination)?; }
    let start = audit.clone();
    let Some(target) = local_tools::pick(window.clone(), move |owner| folder_picker::choose(owner, start.as_deref(), simplified_chinese))
        .await.map_err(|_| ExtractError::Unavailable)? else { return Ok(None); };
    if stop.load(Ordering::Acquire) {
        return Ok(Some(BatchResult { items: (0..count).map(|_| Outcome::Cancelled).collect() }));
    }

    use tauri::Manager;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let cancelled = || stop.load(Ordering::Acquire);
        let target = approved_destination(&source, &target, audit.as_deref())?;
        let items = match selection {
            Selection::Plain { entries } => {
                storage::inspect_snapshot(&source.path, None)?;
                let database = source.path.join("Manifest.db");
                let _pin = storage::pin_readonly_manifest(&database)?;
                storage::require_no_sidecars(&source.path)?;
                run_selection(entries, &cancelled, |entry| save_plain(&source, &target, entry, &cancelled))
            }
            Selection::Encrypted { rows } => run_selection(rows, &cancelled, |row| {
                desktop.encrypted_backups.save_batch_file(token, row, &target, &cancelled)
            }),
        };
        Ok(Some(BatchResult { items }))
    }).await.map_err(|_| ExtractError::Unavailable)?
}

fn validate_selection<T: std::hash::Hash + Eq>(items: &[T]) -> Result<usize, ExtractError> {
    if items.is_empty() || items.len() > MAX_SELECTION ||
        items.iter().collect::<std::collections::HashSet<_>>().len() != items.len() {
        return Err(ExtractError::InvalidSelection);
    }
    Ok(items.len())
}

pub(super) fn approved_destination(source: &Destination, target: &Path, audit: Option<&Path>) -> Result<Destination, ExtractError> {
    let target = Destination::open(target).map_err(|_| ExtractError::InvalidDestination)?;
    if source.contains(&target).map_err(|_| ExtractError::InvalidDestination)? {
        return Err(ExtractError::InvalidDestination);
    }
    if let Some(audit) = audit {
        let allowed = Destination::open(audit).map_err(|_| ExtractError::InvalidDestination)?;
        if !allowed.contains(&target).map_err(|_| ExtractError::InvalidDestination)? {
            return Err(ExtractError::InvalidDestination);
        }
    }
    Ok(target)
}

fn run_selection<T>(
    selection: Vec<T>, cancelled: &impl Fn() -> bool, mut save: impl FnMut(T) -> Result<Extracted, ExtractError>,
) -> Vec<Outcome> {
    selection.into_iter().map(|item| {
        if cancelled() { return Outcome::Cancelled; }
        match save(item) {
            Ok(file) => Outcome::Saved { file },
            Err(ExtractError::Cancelled) => Outcome::Cancelled,
            Err(error) => Outcome::Failed { error },
        }
    }).collect()
}

fn save_plain(source: &Destination, target: &Destination, entry: LogicalFile, cancelled: &impl Fn() -> bool)
    -> Result<Extracted, ExtractError>
{
    let name = name(&entry.domain, &entry.path).ok_or(ExtractError::InvalidSelection)?;
    let id = extract::manifest_id(source, &entry.domain, &entry.path)?.ok_or(ExtractError::MissingFiles)?;
    let payload = extract::open_payload(source, &id)?;
    extract::write_verified(target, name, cancelled, |output| {
        extract::copy_source(&payload.file, output, cancelled)
    }, extract::publish)
}

pub(super) fn map_encrypted(error: encrypted::Error) -> ExtractError {
    match error {
        encrypted::Error::Missing => ExtractError::MissingFiles,
        encrypted::Error::Locked => ExtractError::Cancelled,
        encrypted::Error::Damaged => ExtractError::Corrupt,
        _ => ExtractError::InvalidSelection,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs, io};

    #[test]
    fn batch_stops_without_exposing_a_partial_file_and_keeps_committed_output() {
        let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let scratch = tempfile::tempdir_in(work).unwrap();
        let source_path = scratch.path().join("Backup");
        let output_path = scratch.path().join("Export");
        fs::create_dir(&source_path).unwrap();
        fs::create_dir(&output_path).unwrap();
        let source = Destination::open(&source_path).unwrap();
        assert!(matches!(approved_destination(&source, &source_path, None), Err(ExtractError::InvalidDestination)));
        let target = approved_destination(&source, &output_path, None).unwrap();
        let stopped = Cell::new(false);
        let cancelled = || stopped.get();
        let bytes = vec![7; 128 * 1024];
        let result = run_selection(vec!["first.txt", "incomplete.txt", "unstarted.txt"], &cancelled, |name| {
            extract::write_verified(&target, name, &cancelled, |output| {
                if name == "incomplete.txt" {
                    let input = io::Cursor::new(&bytes);
                    let reads = Cell::new(0);
                    return extract::transfer(input, output, &|| {
                        reads.set(reads.get() + 1);
                        if reads.get() == 2 { stopped.set(true); }
                        stopped.get()
                    });
                }
                extract::transfer(bytes.as_slice(), output, &cancelled)
            }, extract::publish)
        });
        assert!(matches!(result.as_slice(), [Outcome::Saved { .. }, Outcome::Cancelled, Outcome::Cancelled]));
        assert_eq!(fs::read(output_path.join("first.txt")).unwrap(), bytes);
        assert_eq!(fs::read_dir(output_path).unwrap().count(), 1);
        assert!(name("HomeDomain", "Documents/../outside.txt").is_none());
        assert!(name("CameraRollDomain", "Media/DCIM/CON.txt").is_none());
    }
}

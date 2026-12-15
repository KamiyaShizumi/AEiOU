// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::HashSet, sync::atomic::Ordering};
use serde::Serialize;
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;

use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::{Destination, windows_component}};
use super::{albums::{self, DOMAIN}, batch, content, extract::{self, ExtractError}};

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ExportError { Busy, InvalidSelection, InvalidDestination, Unavailable }

impl From<content::Error> for ExportError {
    fn from(error: content::Error) -> Self {
        match error {
            content::Error::Busy => Self::Busy,
            content::Error::InvalidDestination => Self::InvalidDestination,
            _ => Self::InvalidSelection,
        }
    }
}

struct Original { name: String, folder: Option<String> }

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome { Saved, Exists, Missing, Corrupt, Unsupported, Cancelled, Failed }

#[derive(Serialize)]
struct ResultRow { name: String, output: Option<String>, status: Outcome }

#[derive(Serialize)]
pub(crate) struct AlbumExportResult { cancelled: bool, items: Vec<ResultRow> }

#[tauri::command]
pub(crate) async fn export_backup_album(
    window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid, encrypted: bool, album: u32,
    mut members: Vec<u32>, operation: Uuid, simplified_chinese: bool,
) -> Result<Option<AlbumExportResult>, ExportError> {
    members.sort_unstable();
    if members.is_empty() || members[0] == 0 || members.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(ExportError::InvalidSelection);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ExportError::Busy)?;
    let (stop, _running) = desktop.backup_batches.begin(operation).map_err(|_| ExportError::Busy)?;
    let app = window.app_handle().clone();
    let originals = tauri::async_runtime::spawn_blocking(move || {
        let desktop = app.state::<Desktop>();
        albums::with_db(&desktop, token, encrypted, |db| {
            let mut stmt = db.prepare(&albums::member_select(db, album, true)?)?;
            members.into_iter().map(|id| {
                stmt.query_row([album, id], |row| Ok(Original { name: row.get(1)?, folder: row.get(2)? }))
                    .map_err(content::Error::from)
            }).collect::<Result<Vec<_>, _>>()
        })
    }).await.map_err(|_| ExportError::Unavailable)??;

    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit { ensure_directory(root).map_err(|_| ExportError::InvalidDestination)?; }
    let start = audit.clone();
    let Some(output) = local_tools::pick(window.clone(), move |owner| folder_picker::choose(owner, start.as_deref(), simplified_chinese))
        .await.map_err(|_| ExportError::Unavailable)?
    else { return Ok(None); };

    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let root = if encrypted {
            desktop.encrypted_backups.batch_root(token).map_err(|_| ExportError::InvalidSelection)?
        } else { content::plain_root(&desktop, token)? };
        let target = batch::approved_destination(&root, &output, audit.as_deref()).map_err(|_| content::Error::InvalidDestination)?;
        let stopped = || stop.load(Ordering::Acquire);
        let names = output_names(&originals);
        let mut items = Vec::with_capacity(originals.len());
        let mut cancelled = false;
        for (original, name) in originals.into_iter().zip(names) {
            let status = if stopped() { Outcome::Cancelled }
                else if let (Some(logical), Some(name)) =
                    (albums::original_path(original.folder.as_deref(), &original.name), name.as_deref())
                {
                    let result = if encrypted {
                        desktop.encrypted_backups.lookup_manifest_entry(token, DOMAIN, &logical).and_then(|(id, record)|
                            desktop.encrypted_backups.save_library(token, &id, record.as_deref().map(Vec::as_slice), &target, name, &stopped))
                    } else {
                        save_plain(&desktop, token, &root, &target, &logical, name, &stopped)
                    };
                    match result {
                        Ok(()) => Outcome::Saved,
                        Err(ExtractError::Exists) => Outcome::Exists,
                        Err(ExtractError::MissingFiles) => Outcome::Missing,
                        Err(ExtractError::Corrupt) => Outcome::Corrupt,
                        Err(ExtractError::InvalidSelection) => Outcome::Unsupported,
                        Err(ExtractError::Cancelled) => Outcome::Cancelled,
                        Err(_) => Outcome::Failed,
                    }
                } else { Outcome::Unsupported };
            cancelled |= matches!(status, Outcome::Cancelled);
            items.push(ResultRow { name: original.name, output: name, status });
        }
        Ok(Some(AlbumExportResult { cancelled, items }))
    }).await.map_err(|_| ExportError::Unavailable)?
}

fn output_names(originals: &[Original]) -> Vec<Option<String>> {
    let originals_reserved: HashSet<_> = originals.iter().map(|item| item.name.to_lowercase()).collect();
    let mut used = HashSet::new();
    originals.iter().map(|item| {
        let name = &item.name;
        if !windows_component(name) || name.starts_with('.') { return None; }
        if used.insert(name.to_lowercase()) { return Some(name.clone()); }
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        for number in 2..=originals.len().saturating_add(1) {
            let suffix = if ext.is_empty() { String::new() } else { format!(".{ext}") };
            let candidate = format!("{stem}-{number}{suffix}");
            let key = candidate.to_lowercase();
            if !windows_component(&candidate) { return None; }
            if !originals_reserved.contains(&key) && used.insert(key) { return Some(candidate); }
        }
        None
    }).collect()
}

fn save_plain(desktop: &Desktop, token: Uuid, root: &Destination, target: &Destination,
    logical: &str, name: &str, stopped: &impl Fn() -> bool,
) -> Result<(), ExtractError> {
    let id = extract::manifest_id(root, DOMAIN, logical)?.ok_or(ExtractError::MissingFiles)?;
    let payload = extract::open_payload(root, &id)?;
    extract::write_verified(target, name, stopped, |out| extract::copy_source(&payload.file, out, stopped), |stage, final_path| {
        content::verify_session_active(desktop, token, false)?;
        extract::publish(stage, final_path)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_names_have_stable_distinct_outputs_without_shadowing_original_names() {
        let items = ["IMG.png", "img.png", "IMG-2.png"].map(|name| Original { name: name.into(), folder: None });
        assert_eq!(output_names(&items), ["IMG.png", "img-3.png", "IMG-2.png"].map(|name| Some(name.into())));
    }
}

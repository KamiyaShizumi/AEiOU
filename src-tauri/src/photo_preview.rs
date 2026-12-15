// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::{Desktop, ensure_directory};

const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0,
    0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 252, 255, 31, 0, 3, 3, 2,
    0, 238, 126, 137, 71, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Photo {
    id: u8,
    album: &'static str,
    name: &'static str,
    bytes: usize,
}

const PHOTOS: [Photo; 3] = [
    Photo { id: 1, album: "camera", name: "IMG_001.png", bytes: PNG.len() },
    Photo { id: 2, album: "shared", name: "IMG_001.png", bytes: PNG.len() },
    Photo { id: 3, album: "camera", name: "IMG_002.png", bytes: PNG.len() },
];

#[derive(Default)]
pub(crate) struct ExportTask {
    running: Mutex<Option<Arc<AtomicBool>>>,
}

#[derive(Serialize)]
pub(crate) struct ExportResult {
    directory: String,
    files: Vec<String>,
}

#[tauri::command]
pub(crate) fn photo_preview_list(desktop: State<'_, Desktop>) -> Result<&'static [Photo], &'static str> {
    if !desktop.photo_preview { return Err("unavailable"); }
    Ok(&PHOTOS)
}

#[tauri::command]
pub(crate) async fn photo_preview_export(
    desktop: State<'_, Desktop>,
    ids: Vec<u8>,
) -> Result<ExportResult, &'static str> {
    if !desktop.photo_preview { return Err("unavailable"); }
    let selected = resolve_selection(&ids)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut running = desktop.export_task.running.lock().map_err(|_| "unavailable")?;
        if running.is_some() { return Err("busy"); }
        *running = Some(Arc::clone(&cancelled));
    }
    let data = desktop.data_dir.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        export(&data, &selected, || cancelled.load(Ordering::Acquire))
    }).await;
    *desktop.export_task.running.lock().map_err(|_| "unavailable")? = None;
    result.map_err(|_| "io")?
}

#[tauri::command]
pub(crate) fn photo_preview_cancel(desktop: State<'_, Desktop>) -> Result<(), &'static str> {
    if !desktop.photo_preview { return Err("unavailable"); }
    if let Some(running) = desktop.export_task.running.lock().map_err(|_| "unavailable")?.as_ref() {
        running.store(true, Ordering::Release);
    }
    Ok(())
}

fn resolve_selection(ids: &[u8]) -> Result<Vec<Photo>, &'static str> {
    if ids.is_empty() || ids.len() > PHOTOS.len() { return Err("selection"); }
    let mut selected = Vec::new();
    for id in ids {
        let photo = PHOTOS.iter().find(|photo| photo.id == *id).ok_or("selection")?;
        if selected.iter().any(|previous: &Photo| previous.id == *id) { return Err("selection"); }
        selected.push(*photo);
    }
    Ok(selected)
}

fn safe_name(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".png")?;
    let upper = stem.to_ascii_uppercase();
    if !stem.is_empty() && stem.len() <= 64 && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && !["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        && !(upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
    {
        return Some(stem);
    }
    None
}

struct Staging {
    path: PathBuf,
    files: Vec<String>,
    published: bool,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.published {
            for name in &self.files { let _ = fs::remove_file(self.path.join(name)); }
            let _ = fs::remove_dir(&self.path);
        }
    }
}

fn export(data: &Path, selected: &[Photo], cancelled: impl Fn() -> bool) -> Result<ExportResult, &'static str> {
    let stems = selected.iter().map(|photo| safe_name(photo.name).ok_or("selection"))
        .collect::<Result<Vec<_>, _>>()?;
    if cancelled() { return Err("cancelled"); }
    let root = data.join("exports");
    ensure_directory(data).map_err(|_| "io")?;
    ensure_directory(&root).map_err(|_| "io")?;
    let id = Uuid::new_v4();
    let output = root.join(format!("Photos-{id}"));
    let path = root.join(format!(".pending-{id}"));
    fs::create_dir(&path).map_err(|_| "io")?;
    let mut stage = Staging { path, files: Vec::new(), published: false };

    for stem in stems {
        if cancelled() { return Err("cancelled"); }
        let mut names = std::iter::once(format!("{stem}.png"))
            .chain((2..=PHOTOS.len()).map(|suffix| format!("{stem}-{suffix}.png")));
        let (name, mut file) = loop {
            let name = names.next().ok_or("io")?;
            match OpenOptions::new().write(true).create_new(true).open(stage.path.join(&name)) {
                Ok(file) => break (name, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("io"),
            }
        };
        stage.files.push(name.clone());
        file.write_all(PNG).and_then(|()| file.sync_all()).map_err(|_| "io")?;
        drop(file);
        if fs::read(stage.path.join(name)).map_err(|_| "io")? != PNG { return Err("verification"); }
    }

    if cancelled() { return Err("cancelled"); }
    publish(&stage.path, &output).map_err(|_| "io")?;
    stage.published = true;
    Ok(ExportResult { directory: output.to_string_lossy().into_owned(), files: std::mem::take(&mut stage.files) })
}

#[cfg(windows)]
pub(crate) fn publish(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;

    let from: Vec<_> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<_> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn publish(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.try_exists()? && !to.try_exists()? { return fs::rename(from, to); }
    Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn rejects_unlisted_selection_and_unsafe_filenames() {
        for selection in [&[][..], &[1, 1], &[99]] { assert!(resolve_selection(selection).is_err()); }
        for name in ["../x.png", "a\\x.png", "d:x.png", "CON.png", "LPT1.png", "x .png", "x.jpg"] {
            assert_eq!(safe_name(name), None, "{name}");
        }
        assert_eq!(safe_name("IMG_001.png"), Some("IMG_001"));
    }

    #[test]
    fn verifies_bytes_and_keeps_same_names_and_previous_exports() {
        let root = tempfile::tempdir().unwrap();
        let photos = resolve_selection(&[1, 2]).unwrap();
        let first = export(root.path(), &photos, || false).unwrap();
        let second = export(root.path(), &photos, || false).unwrap();
        assert_ne!(first.directory, second.directory);
        assert_eq!(first.files, ["IMG_001.png", "IMG_001-2.png"]);
        for name in first.files {
            assert_eq!(fs::read(Path::new(&first.directory).join(name)).unwrap(), PNG);
        }
        assert_eq!(fs::read_dir(root.path().join("exports")).unwrap().count(), 2);
    }

    #[test]
    fn cancellation_after_writing_one_file_leaves_no_partial_export() {
        let root = tempfile::tempdir().unwrap();
        let photos = resolve_selection(&[1, 2]).unwrap();
        let calls = Cell::new(0);
        let result = export(root.path(), &photos, || {
            calls.set(calls.get() + 1);
            calls.get() == 3
        });
        assert!(matches!(result, Err("cancelled")));
        assert_eq!(fs::read_dir(root.path().join("exports")).unwrap().count(), 0);
    }

    #[test]
    fn publishing_refuses_an_existing_directory() {
        let base = tempfile::tempdir().unwrap();
        let source = base.path().join("source");
        let destination = base.path().join("destination");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        assert!(publish(&source, &destination).is_err());
        assert!(source.is_dir());
        assert!(destination.is_dir());
    }

    #[test]
    fn rejects_a_non_directory_export_root_and_preserves_its_contents() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("exports");
        fs::write(&path, b"existing local file").unwrap();
        let photos = resolve_selection(&[1]).unwrap();
        assert!(matches!(export(root.path(), &photos, || false), Err("io")));
        assert_eq!(fs::read(path).unwrap(), b"existing local file");
    }
}

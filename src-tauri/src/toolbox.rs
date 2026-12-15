// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
};

use ring::digest::{Context, SHA256};
use serde::Serialize;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

use crate::{Desktop, media_destination::{Destination, FileIdentity, file_identity}, platform::is_redirected_directory};

const MAX_ROOTS: usize = 8;
const MAX_ENTRIES: usize = 2_000;
const MAX_DEPTH: usize = 16;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_HASH_BYTES: u64 = 512 * 1024 * 1024;
const MAX_GROUPS: usize = 100;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScanError { Busy, Unavailable, InvalidFolder, FolderLimit }

#[derive(Clone, Serialize)]
struct FolderChoice { id: Uuid, name: String }

#[derive(Clone)]
struct FolderGrant { choice: FolderChoice, path: PathBuf, identity: FileIdentity }

#[derive(Default)]
pub(crate) struct DuplicateFolders(Mutex<Vec<FolderGrant>>);

impl DuplicateFolders {
    fn selected(&self, ids: &[Uuid]) -> Result<Vec<FolderGrant>, ScanError> {
        if ids.len() > MAX_ROOTS { return Err(ScanError::FolderLimit); }
        let grants = self.0.lock().map_err(|_| ScanError::Unavailable)?;
        let mut seen = HashSet::new();
        ids.iter().map(|id| {
            if !seen.insert(*id) { return Err(ScanError::InvalidFolder); }
            grants.iter().find(|grant| grant.choice.id == *id).cloned().ok_or(ScanError::InvalidFolder)
        }).collect()
    }
}

#[derive(Serialize)]
pub(crate) struct FolderSelection { folders: Vec<FolderChoice>, added: bool }

#[derive(Serialize)]
pub(crate) struct Scan {
    checked: usize,
    limited: bool,
    groups: Vec<DuplicateGroup>,
}

#[derive(Serialize)]
struct DuplicateGroup { bytes: u64, paths: Vec<DuplicatePath> }

#[derive(Serialize)]
struct DuplicatePath { root: usize, path: String }

#[tauri::command]
pub(crate) async fn choose_duplicate_folder(
    window: WebviewWindow, desktop: State<'_, Desktop>, active_ids: Vec<Uuid>, simplified_chinese: bool,
) -> Result<Option<FolderSelection>, ScanError> {
    if desktop.photo_preview && desktop.workflow_audit.is_none() { return Err(ScanError::Unavailable); }
    let _permit = desktop.toolbox_slot.clone().try_acquire_owned().map_err(|_| ScanError::Busy)?;
    let mut grants = desktop.duplicate_folders.selected(&active_ids)?;
    if grants.len() >= MAX_ROOTS { return Err(ScanError::FolderLimit); }
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-files"));
    let start = audit.clone();
    let owner = window.clone();
    let (send, answer) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let _ = send.send(crate::folder_picker::choose_scan(&owner, start.as_deref(), simplified_chinese));
    }).map_err(|_| ScanError::Unavailable)?;
    let Some(path) = answer.await.map_err(|_| ScanError::Unavailable)?.map_err(|_| ScanError::Unavailable)? else {
        return Ok(None);
    };
    let folder = tauri::async_runtime::spawn_blocking(move || {
        let root = Destination::open(&path).map_err(|_| ScanError::InvalidFolder)?;
        if let Some(audit) = audit {
            let allowed = Destination::open(&audit).map_err(|_| ScanError::InvalidFolder)?;
            if !root.path.starts_with(&allowed.path) { return Err(ScanError::InvalidFolder); }
        }
        let identity = root.identity().map_err(|_| ScanError::InvalidFolder)?;
        let name = root.path.file_name().unwrap_or(root.path.as_os_str()).to_string_lossy().into_owned();
        Ok::<_, ScanError>(FolderGrant {
            choice: FolderChoice { id: Uuid::new_v4(), name }, path: root.path, identity,
        })
    }).await.map_err(|_| ScanError::Unavailable)??;
    let mut stored = desktop.duplicate_folders.0.lock().map_err(|_| ScanError::Unavailable)?;
    let added = grants.iter().all(|choice| choice.identity != folder.identity);
    if added { grants.push(folder); }
    let folders = grants.iter().map(|grant| grant.choice.clone()).collect();
    *stored = grants;
    Ok(Some(FolderSelection { folders, added }))
}

#[tauri::command]
pub(crate) async fn find_duplicates(desktop: State<'_, Desktop>, folder_ids: Vec<Uuid>) -> Result<Scan, ScanError> {
    if desktop.photo_preview && desktop.workflow_audit.is_none() { return Err(ScanError::Unavailable); }
    let permit = desktop.toolbox_slot.clone().try_acquire_owned().map_err(|_| ScanError::Busy)?;
    let grants = desktop.duplicate_folders.selected(&folder_ids)?;
    if grants.is_empty() { return Err(ScanError::InvalidFolder); }
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let roots = grants.into_iter().map(|grant| {
            let root = Destination::open(&grant.path).map_err(|_| ScanError::InvalidFolder)?;
            if root.identity().ok() != Some(grant.identity) { return Err(ScanError::InvalidFolder); }
            Ok(root)
        }).collect::<Result<Vec<_>, _>>()?;
        scan(&roots).map_err(|_| ScanError::Unavailable)
    }).await.map_err(|_| ScanError::Unavailable)?
}

fn scan(roots: &[Destination]) -> io::Result<Scan> {
    // Scan all chosen roots first. An explicitly chosen child gets its own depth budget,
    // and revisiting it through an ancestor never adds its entries again.
    let mut pending: VecDeque<_> = roots.iter().enumerate().map(|(root, folder)| (folder.path.clone(), 0, root)).collect();
    let mut seen_folders = HashSet::new();
    let mut sizes: BTreeMap<u64, Vec<(PathBuf, usize)>> = BTreeMap::new();
    let mut visited = 0;
    let mut limited = false;
    'scan: while let Some((path, depth, root)) = pending.pop_front() {
        let directory = match Destination::open(&path).and_then(|guard| {
            if !seen_folders.insert(guard.identity()?) { return Ok(None); }
            Ok(Some((fs::read_dir(&guard.path)?, guard)))
        }) {
            Ok(directory) => directory,
            Err(error) if depth == 0 => return Err(error),
            Err(_) => { limited = true; continue; }
        };
        let Some((entries, _guard)) = directory else { continue; };
        for entry in entries {
            visited += 1;
            if visited > MAX_ENTRIES { limited = true; break 'scan; }
            let Ok(entry) = entry else { limited = true; continue; };
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else { limited = true; continue; };
            if is_redirected_directory(&metadata) {
                limited = true;
            } else if metadata.is_dir() && depth < MAX_DEPTH {
                pending.push_back((entry.path(), depth + 1, root));
            } else if metadata.is_file() && metadata.len() <= MAX_FILE {
                sizes.entry(metadata.len()).or_default().push((entry.path(), root));
            } else {
                limited = true;
            }
        }
    }

    let mut remaining = MAX_HASH_BYTES;
    let mut checked = 0;
    let mut groups = Vec::new();
    for (size, paths) in sizes {
        if paths.len() < 2 { checked += paths.len(); continue; }
        let mut by_content: BTreeMap<[u8; 32], Vec<DuplicatePath>> = BTreeMap::new();
        let mut seen_files = HashSet::new();
        for (path, root) in paths {
            if size > remaining { limited = true; break; }
            let hash = match hash_file(&path, size, &mut seen_files, &mut remaining) {
                Ok(Some(hash)) => hash,
                Ok(None) => continue,
                Err(_) => { limited = true; continue; }
            };
            checked += 1;
            let local = path.strip_prefix(&roots[root].path).map_err(io::Error::other)?;
            by_content.entry(hash).or_default().push(DuplicatePath { root, path: local.to_string_lossy().into_owned() });
        }
        for mut paths in by_content.into_values().filter(|paths| paths.len() > 1) {
            if groups.len() == MAX_GROUPS { limited = true; break; }
            paths.sort_by(|a, b| (a.root, &a.path).cmp(&(b.root, &b.path)));
            groups.push(DuplicateGroup { bytes: size, paths });
        }
    }
    Ok(Scan { checked, limited, groups })
}

fn hash_file(
    path: &Path, size: u64, seen: &mut HashSet<FileIdentity>, remaining: &mut u64,
) -> io::Result<Option<[u8; 32]>> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let _guard = Destination::open(parent)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file: File = options.open(path)?;
    let before = file.metadata()?;
    if !before.is_file() || before.len() != size || is_redirected_directory(&before) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let identity = file_identity(&file)?;
    if seen.contains(&identity) { return Ok(None); }
    *remaining -= size;
    let mut source = (&file).take(size + 1);
    let mut context = Context::new(&SHA256);
    let mut bytes = [0; 32 * 1024];
    let mut read = 0;
    loop {
        let n = source.read(&mut bytes)?;
        if n == 0 { break; }
        read += n as u64;
        context.update(&bytes[..n]);
    }
    let after = file.metadata()?;
    if read != size || after.len() != size || before.modified()? != after.modified()? {
        return Err(io::ErrorKind::InvalidData.into());
    }
    seen.insert(identity);
    Ok(Some(context.finish().as_ref().try_into().expect("SHA-256 emits 32 bytes")))
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let folder = data.join("synthetic-files");
    match fs::create_dir(&folder) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(error),
    }
    let selected = folder.join("Synthetic-Destination");
    fs::create_dir(&selected)?;
    fs::create_dir(selected.join("sub"))?;
    fs::write(selected.join("sample-a.txt"), b"synthetic duplicate")?;
    fs::write(selected.join("sub/sample-b.txt"), b"synthetic duplicate")?;
    fs::write(selected.join("same-size.txt"), b"synthetic different")?;
    let second = folder.join("Synthetic-Second");
    fs::create_dir(&second)?;
    fs::write(second.join("copy.txt"), b"synthetic duplicate")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_equal_bytes_in_selected_root_without_grouping_equal_sizes() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&target).unwrap();
        let scratch = tempfile::tempdir_in(target).unwrap();
        create_fixtures(scratch.path()).unwrap();
        let selected = scratch.path().join("synthetic-files/Synthetic-Destination");
        let found = scan(&[Destination::open(&selected).unwrap()]).unwrap();
        assert_eq!(found.checked, 3);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.groups[0].paths.len(), 2);
        assert_eq!(fs::read(selected.join("same-size.txt")).unwrap(), b"synthetic different");
    }

    #[test]
    fn combines_roots_without_counting_nested_paths_or_hard_links_twice() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&target).unwrap();
        let scratch = tempfile::tempdir_in(target).unwrap();
        create_fixtures(scratch.path()).unwrap();
        let base = scratch.path().join("synthetic-files");
        let a = base.join("Synthetic-Destination");
        let b = base.join("Synthetic-Second");
        fs::hard_link(a.join("sample-a.txt"), b.join("alias.txt")).unwrap();
        let roots = [&base, &a, &b].map(|folder| Destination::open(folder).unwrap());
        let result = scan(&roots).unwrap();
        assert_eq!(result.checked, 4);
        assert_eq!(result.groups.len(), 1);
        let matches = &result.groups[0].paths;
        assert_eq!(matches.len(), 3);
        assert!(matches.iter().all(|item| item.root != 0));
        assert!(matches.iter().any(|item| item.path == "copy.txt"));
    }
}

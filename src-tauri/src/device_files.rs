// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use ios_core::services::afc::AfcClient;
use serde::Serialize;
use tauri::State;
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream}, time::{sleep, timeout}};
use uuid::Uuid;

use crate::{
    Desktop, backup::BackupError, device_file_save::Stamp,
    photo_index::{is_type, media_error, open_for_desktop, safe_segment, stat}, usb::DeviceLink,
};

const MAX_ENTRIES: usize = 80;
const MAX_DEPTH: usize = 8;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Folder {
    scan_id: Uuid,
    entries: Vec<Entry>,
    limited: bool,
    skipped: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct Entry {
    pub(crate) name: String,
    directory: bool,
    bytes: Option<u64>,
    #[serde(skip)]
    pub(crate) stamp: Option<Stamp>,
}

pub(crate) fn check_device(desktop: &Desktop, device: &str) -> Result<Option<bool>, BackupError> {
    if desktop.workflow_audit == Some("files") {
        return match device {
            "fixture-files-a" => Ok(Some(false)),
            "fixture-files-b" => Ok(Some(true)),
            "fixture-files-trust" => Err(BackupError::TrustRequired),
            _ => Err(BackupError::DeviceNotFound),
        };
    }
    if desktop.photo_preview { return Err(BackupError::OperationUnavailable); }
    desktop.devices.details_target(device)?;
    Ok(None)
}

pub(crate) async fn open(desktop: &Desktop, device: &str, saving: bool) -> Result<AfcClient<DeviceLink>, BackupError> {
    if let Some(device_b) = check_device(desktop, device)? { return Ok(fixture(device_b, saving)); }
    open_for_desktop(desktop, device).await
}

#[tauri::command]
pub(crate) async fn list_device_files(
    desktop: State<'_, Desktop>, device_id: String, segments: Vec<String>,
) -> Result<Folder, BackupError> {
    if segments.len() > MAX_DEPTH || !segments.iter().all(|part| visible_segment(part)) {
        return Err(BackupError::OperationUnavailable);
    }
    let scan_id = Uuid::new_v4();
    desktop.device_files.begin_listing(scan_id, device_id.clone(), segments.clone());
    let folder = timeout(Duration::from_secs(10), async {
        let _access = desktop.devices.lock_scan().await;
        let mut client = open(&desktop, &device_id, false).await?;
        read_folder(&mut client, &segments, scan_id).await
    }).await.map_err(|_| BackupError::BackendUnavailable)??;
    desktop.device_files.remember(scan_id, &folder.entries);
    Ok(folder)
}

fn visible_segment(segment: &str) -> bool {
    safe_segment(segment) && !segment.starts_with('.')
}

pub(crate) fn path(segments: &[String]) -> String {
    format!("/{}", segments.join("/"))
}

async fn read_folder<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, segments: &[String], scan_id: Uuid,
) -> Result<Folder, BackupError> {
    if segments.len() > MAX_DEPTH || !segments.iter().all(|part| visible_segment(part)) {
        return Err(BackupError::OperationUnavailable);
    }
    // "/" is the virtual root of standard AFC. Check every selected directory before listing.
    for depth in 0..=segments.len() {
        if !stat(client, &path(&segments[..depth])).await.map_err(media_error)?
            .is_some_and(|info| is_type(&info, "S_IFDIR"))
        {
            return Err(BackupError::OperationUnavailable);
        }
    }
    let folder = path(segments);
    let mut names = client.list_dir(&folder).await.map_err(media_error)?;
    names.retain(|name| name != "." && name != "..");
    let mut skipped = names.iter().any(|name| !visible_segment(name));
    names.retain(|name| visible_segment(name));
    names.sort_unstable();
    names.dedup();
    let limited = names.len() > MAX_ENTRIES;
    let mut entries = Vec::new();
    for name in names.into_iter().take(MAX_ENTRIES) {
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        let info = match stat(client, &path).await {
            Ok(Some(info)) => info,
            Ok(None) | Err(ios_core::services::afc::AfcError::Status(
                ios_core::services::afc::AfcStatusCode::PermDenied,
            )) => { skipped = true; continue; }
            Err(error) => return Err(media_error(error)),
        };
        let directory = is_type(&info, "S_IFDIR");
        if !directory && !is_type(&info, "S_IFREG") { skipped = true; continue; }
        let stamp = Stamp::read(&info);
        let bytes = stamp.as_ref().map(|stamp| stamp.bytes).filter(|size| *size < 1_u64 << 53);
        entries.push(Entry { name, directory, bytes, stamp });
    }
    entries.sort_by(|a, b| (!a.directory, &a.name).cmp(&(!b.directory, &b.name)));
    Ok(Folder { scan_id, entries, limited, skipped })
}

fn fixture(device_b: bool, saving: bool) -> AfcClient<DeviceLink> {
    let (client, peer) = tokio::io::duplex(32 * 1024);
    tokio::spawn(async move { let _ = serve_fixture(peer, device_b, saving).await; });
    AfcClient::new(Box::new(client))
}

const TEST_BYTES: usize = 4 * 1024 * 1024 + 19;

fn fixture_bytes(path: &str, device_b: bool) -> Option<usize> {
    match (path, device_b) {
        ("/Documents/payload.bin" | "/Documents/offline.bin" | "/Documents/redirected.bin", false) => Some(TEST_BYTES),
        ("/root.txt" | "/Documents/readme.txt", false) | ("/second.txt", true) => Some(42),
        _ => None,
    }
}

async fn serve_fixture(mut peer: DuplexStream, device_b: bool, saving: bool) -> std::io::Result<()> {
    let mut opened = None;
    let invalid = std::io::ErrorKind::InvalidData;
    loop {
        let mut header = [0u8; 40];
        peer.read_exact(&mut header).await?;
        let number = |offset| u64::from_le_bytes(header[offset..offset + 8].try_into().unwrap());
        let size = number(8).checked_sub(40).filter(|len| *len <= 2048).ok_or(invalid)?;
        let operation = number(32);
        let mut input = vec![0; size as usize];
        peer.read_exact(&mut input).await?;
        let path = |from| std::str::from_utf8(input.get(from..).and_then(|suffix| suffix.strip_suffix(b"\0"))
            .ok_or(invalid)?).map_err(std::io::Error::other);
        let value = |from: usize| u64::from_le_bytes(input[from..from + 8].try_into().unwrap());
        let (op, prefix, data) = match operation {
            3 => {
                let data: &[u8] = match (path(0)?, device_b) {
                    ("/", false) => {
                        sleep(Duration::from_millis(650)).await;
                        b".\0..\0Documents\0Empty\0shortcut\0root.txt\0../escape\0"
                    }
                    ("/", true) => b"second.txt\0",
                    ("/Documents", false) => b"readme.txt\0unknown.txt\0payload.bin\0offline.bin\0redirected.bin\0",
                    ("/Empty", false) => b"",
                    _ => return Err(invalid.into()),
                };
                (2u64, vec![], data.to_vec())
            }
            10 => {
                let name = path(0)?;
                let data = match (name, device_b) {
                    ("/", _) | ("/Documents" | "/Empty", false) => b"st_ifmt\0S_IFDIR\0".to_vec(),
                    ("/Documents/unknown.txt", false) => b"st_ifmt\0S_IFREG\0".to_vec(),
                    ("/shortcut", false) => b"st_ifmt\0S_IFLNK\0LinkTarget\0/hidden-target\0".to_vec(),
                    ("/Documents/redirected.bin", false) if saving =>
                        b"st_ifmt\0S_IFREG\0LinkTarget\0/hidden-target\0".to_vec(),
                    _ => match fixture_bytes(name, device_b) {
                        Some(bytes) => format!("st_ifmt\0S_IFREG\0st_size\0{bytes}\0st_mtime\x00100\0st_ino\x00200\0").into_bytes(),
                        None => return Err(invalid.into()),
                    },
                };
                (2, vec![], data)
            }
            13 if saving && input.len() >= 9 && value(0) == 1 && opened.is_none() => {
                let name = path(8)?;
                if name == "/Documents/redirected.bin" { return Err(invalid.into()); }
                let bytes = fixture_bytes(name, device_b).ok_or(invalid)?;
                opened = Some((bytes, name.ends_with("/offline.bin")));
                (14, 1_u64.to_le_bytes().to_vec(), vec![])
            }
            39 if input.len() == 24 && value(0) == 1 => {
                let (bytes, offline) = opened.ok_or(invalid)?;
                let (count, offset) = (value(8) as usize, value(16) as usize);
                if count > crate::media_export::CHUNK_BYTES || offset > bytes { return Err(invalid.into()); }
                if offset > 0 && offline { return Ok(()); }
                if bytes == TEST_BYTES { sleep(Duration::from_millis(95)).await; }
                let data = (offset..(offset + count).min(bytes)).map(|i| (i % 251) as u8).collect();
                (2, vec![], data)
            }
            20 if input.len() == 8 && value(0) == 1 && opened.take().is_some() =>
                (1, 0_u64.to_le_bytes().to_vec(), vec![]),
            _ => return Err(invalid.into()),
        };
        header[8..16].copy_from_slice(&(40 + prefix.len() as u64 + data.len() as u64).to_le_bytes());
        header[16..24].copy_from_slice(&(40 + prefix.len() as u64).to_le_bytes());
        header[32..40].copy_from_slice(&op.to_le_bytes());
        peer.write_all(&header).await?;
        peer.write_all(&prefix).await?;
        peer.write_all(&data).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_normal_children_without_following_links_or_opening_files() {
        let mut client = fixture(false, false);
        let root = read_folder(&mut client, &[], Uuid::new_v4()).await.ok().unwrap();
        assert!(root.skipped);
        assert_eq!(root.entries.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>(), ["Documents", "Empty", "root.txt"]);
        let child = read_folder(&mut client, &["Documents".into()], Uuid::new_v4()).await.ok().unwrap();
        assert_eq!(child.entries.iter().find(|e| e.name == "readme.txt").unwrap().bytes, Some(42));
        assert_eq!(child.entries.iter().find(|e| e.name == "unknown.txt").unwrap().bytes, None);
        assert!(matches!(read_folder(&mut client, &["shortcut".into()], Uuid::new_v4()).await, Err(BackupError::OperationUnavailable)));
        assert!(matches!(read_folder(&mut client, &["..".into()], Uuid::new_v4()).await, Err(BackupError::OperationUnavailable)));
    }
}

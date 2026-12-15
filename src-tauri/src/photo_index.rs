// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use ios_core::services::afc::{self, AfcClient, AfcError, AfcFileInfo, AfcStatusCode};
use serde::Serialize;
use tauri::State;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;

use crate::{Desktop, backup::BackupError, usb::{DeviceLink, LinkError, UsbDevice, UsbMux}};
use uuid::Uuid;

pub(crate) const DCIM: &str = "/DCIM";
const MAX_FOLDERS: usize = 48;
const MAX_ENTRIES_PER_FOLDER: usize = 512;
const MAX_PHOTOS: usize = 100;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MediaIndex {
    pub(crate) scan_id: Uuid,
    pub(crate) entries: Vec<MediaEntry>,
    limited: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct MediaEntry {
    pub(crate) folder: String,
    pub(crate) name: String,
    pub(crate) bytes: u64,
}

#[tauri::command]
pub(crate) async fn list_device_photos(
    desktop: State<'_, Desktop>,
    device_id: String,
) -> Result<MediaIndex, BackupError> {
    if desktop.photo_preview && !desktop.media_audit { return Err(BackupError::OperationUnavailable); }
    let _access = desktop.devices.lock_scan().await;
    desktop.media_exports.forget_index();
    let index = timeout(Duration::from_secs(10), async {
        let mut client = open_for_desktop(&desktop, &device_id).await?;
        read_index(&mut client).await.map_err(media_error)
    }).await.map_err(|_| BackupError::BackendUnavailable)??;
    desktop.media_exports.remember_index(device_id, index.clone());
    Ok(index)
}

pub(crate) async fn open_for_desktop(
    desktop: &Desktop, device_id: &str,
) -> Result<AfcClient<DeviceLink>, BackupError> {
    if desktop.media_audit {
        return if device_id == crate::media_fixture::DEVICE_ID {
            Ok(crate::media_fixture::client(crate::media_fixture::Fault::None))
        } else { Err(BackupError::DeviceNotFound) };
    }
    if desktop.photo_preview { return Err(BackupError::OperationUnavailable); }
    let target = desktop.devices.details_target(device_id)?;
    if desktop.backups.active_device().as_ref().is_some_and(|id| id.eq_ignore_ascii_case(&target.udid)) {
        return Err(BackupError::TaskInProgress);
    }
    open(&target).await.map_err(Into::into)
}

async fn open(target: &UsbDevice) -> Result<AfcClient<DeviceLink>, LinkError> {
    let mux = UsbMux::default();
    let device = mux.devices().await?.into_iter()
        .find(|candidate| candidate.udid.eq_ignore_ascii_case(&target.udid))
        .ok_or(LinkError::Disconnected)?;
    let mut session = mux.lockdown(&device).await?;
    let stream = session.service(afc::SERVICE_NAME).await?;
    let _ = timeout(Duration::from_millis(250), session.close()).await;
    Ok(AfcClient::new(stream))
}

pub(crate) fn media_error(error: AfcError) -> BackupError {
    match error {
        AfcError::Status(AfcStatusCode::ServiceNotConnected) => BackupError::DeviceDisconnected,
        AfcError::Io(ref error) if error.kind() == std::io::ErrorKind::UnexpectedEof => BackupError::DeviceDisconnected,
        AfcError::Status(AfcStatusCode::PermDenied | AfcStatusCode::OpNotSupported) => BackupError::OperationUnavailable,
        _ if ios_core::classify_error(&error) == ios_core::ErrorClass::Disconnected => BackupError::DeviceDisconnected,
        _ => BackupError::BackendUnavailable,
    }
}

pub(crate) fn safe_segment(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && name != "." && name != ".."
        && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}

pub(crate) fn media_name(name: &str) -> bool {
    safe_segment(name) && !name.starts_with('.') && name.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(extension.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "heic" | "heif" | "dng" | "mov" | "mp4")
    })
}

pub(crate) async fn stat<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, path: &str,
) -> Result<Option<AfcFileInfo>, AfcError> {
    match client.stat_info(path).await {
        Ok(info) => Ok(Some(info)),
        Err(AfcError::Status(AfcStatusCode::ObjectNotFound)) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn is_type(info: &AfcFileInfo, file_type: &str) -> bool {
    info.file_type.as_deref() == Some(file_type) && info.link_target.is_none()
}

async fn folder_names<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, path: &str, accepts: impl Fn(&str) -> bool, max: usize,
) -> Result<(Vec<String>, bool), AfcError> {
    let mut names = match client.list_dir(path).await {
        Ok(names) => names,
        Err(AfcError::Status(AfcStatusCode::ObjectNotFound)) => return Ok((Vec::new(), false)),
        Err(error) => return Err(error),
    };
    names.retain(|name| accepts(name));
    names.sort_unstable();
    names.dedup();
    let limited = names.len() > max;
    names.truncate(max);
    Ok((names, limited))
}

async fn read_index<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>,
) -> Result<MediaIndex, AfcError> {
    let mut index = MediaIndex { scan_id: Uuid::new_v4(), entries: Vec::new(), limited: false };
    let Some(root) = stat(client, DCIM).await? else { return Ok(index); };
    if !is_type(&root, "S_IFDIR") { return Err(AfcError::Status(AfcStatusCode::PermDenied)); }
    let (folders, limited) = folder_names(client, DCIM, |name| safe_segment(name) && !name.starts_with('.'), MAX_FOLDERS).await?;
    index.limited = limited;
    for folder in folders {
        let path = format!("{DCIM}/{folder}");
        let Some(info) = stat(client, &path).await? else { continue; };
        if !is_type(&info, "S_IFDIR") { continue; }
        let (names, limited) = folder_names(client, &path, media_name, MAX_ENTRIES_PER_FOLDER).await?;
        index.limited |= limited;
        for name in names {
            if index.entries.len() == MAX_PHOTOS {
                index.limited = true;
                return Ok(index);
            }
            let file = format!("{path}/{name}");
            let Some(info) = stat(client, &file).await? else { continue; };
            if is_type(&info, "S_IFREG") && let Some(bytes) = info.size.filter(|size| *size <= (1_u64 << 53) - 1) {
                index.entries.push(MediaEntry { folder: folder.clone(), name, bytes });
            }
        }
    }
    Ok(index)
}

#[cfg(test)]
pub(crate) fn test_index(entries: Vec<MediaEntry>) -> MediaIndex {
    MediaIndex { scan_id: Uuid::new_v4(), entries, limited: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn reads_only_regular_media_under_dcim_through_the_afc_client() {
        let (client, mut peer) = tokio::io::duplex(4096);
        let fixture = tokio::spawn(async move {
            let exchanges: &[(u8, &str, &[u8])] = &[
                (10, "/DCIM", b"st_ifmt\0S_IFDIR\0"),
                (3, "/DCIM", b"../outside\0Camera\0Other\0"),
                (10, "/DCIM/Camera", b"st_ifmt\0S_IFDIR\0"),
                (3, "/DCIM/Camera", b"IMG_002.JPG\0IMG_002.JPG\0bad.jpg/child\0notes.txt\0link.JPG\0"),
                (10, "/DCIM/Camera/IMG_002.JPG", b"st_ifmt\0S_IFREG\0st_size\x0042\0"),
                (10, "/DCIM/Camera/link.JPG", b"st_ifmt\0S_IFLNK\0LinkTarget\0/private\0"),
                (10, "/DCIM/Other", b"st_ifmt\0S_IFLNK\0LinkTarget\0/private\0"),
            ];
            for (opcode, path, data) in exchanges {
                let mut header = [0u8; 40];
                peer.read_exact(&mut header).await.unwrap();
                assert_eq!(header[32], *opcode);
                let len = u64::from_le_bytes(header[8..16].try_into().unwrap()) as usize;
                let mut body = vec![0; len - 40];
                peer.read_exact(&mut body).await.unwrap();
                assert_eq!(body, [path.as_bytes(), b"\0"].concat());
                header[8..16].copy_from_slice(&(40 + data.len() as u64).to_le_bytes());
                header[16..24].copy_from_slice(&40_u64.to_le_bytes());
                header[32..40].copy_from_slice(&2_u64.to_le_bytes());
                peer.write_all(&header).await.unwrap();
                peer.write_all(data).await.unwrap();
            }
        });
        let index = read_index(&mut AfcClient::new(client)).await.expect("synthetic AFC index");
        fixture.await.unwrap();
        assert_eq!(index.entries.len(), 1);
        assert_eq!(index.entries[0].folder, "Camera");
        assert_eq!(index.entries[0].name, "IMG_002.JPG");
        assert_eq!(index.entries[0].bytes, 42);
        assert!(!index.limited);
    }
}

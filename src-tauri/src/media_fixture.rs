// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(not(test))]
use std::time::Duration;
use ios_core::services::afc::AfcClient;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use crate::usb::DeviceLink;

pub(crate) const DEVICE_ID: &str = "fixture-media";
pub(crate) const JPEG: &[u8] = include_bytes!("../fixtures/synthetic-portrait.jpg");
pub(crate) const PNG: &[u8] = include_bytes!("../fixtures/synthetic-landscape.png");
pub(crate) const LIVE_JPEG: &[u8] = include_bytes!("../fixtures/synthetic-live.jpg");
pub(crate) const LIVE_HEIC: &[u8] = include_bytes!("../fixtures/synthetic-live.heic");
pub(crate) const LIVE_HEIC_NO_ID: &[u8] = include_bytes!("../fixtures/synthetic-live-no-id.heic");
pub(crate) const LIVE_MOV: &[u8] = include_bytes!("../fixtures/synthetic-live.mov");
pub(crate) const UNMATCHED_MOV: &[u8] = include_bytes!("../fixtures/synthetic-live-unmatched.mov");
#[cfg(not(test))]
pub(crate) const FILE_BYTES: usize = 6 * 256 * 1024 + 173;
#[cfg(test)]
pub(crate) const FILE_BYTES: usize = 32 * 1024 * 1024 + 173;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Fault {
    None,
    #[cfg(test)]
    ShortRead,
    #[cfg(test)]
    Disconnect,
}

pub(crate) fn client(fault: Fault) -> AfcClient<DeviceLink> {
    let (stream, peer) = tokio::io::duplex(32 * 1024);
    tokio::spawn(async move { let _ = serve(peer, fault).await; });
    AfcClient::new(Box::new(stream))
}

pub(crate) fn payload(offset: usize, size: usize, seed: usize) -> Vec<u8> {
    (offset..offset + size).map(|at| ((at + seed) % 251) as u8).collect()
}

#[derive(Clone, Copy)]
enum FixtureFile {
    Pattern(usize),
    Bytes(&'static [u8]),
}

impl FixtureFile {
    fn len(self) -> usize {
        match self {
            Self::Pattern(_) => FILE_BYTES,
            Self::Bytes(bytes) => bytes.len(),
        }
    }

    fn chunk(self, offset: usize, count: usize) -> Vec<u8> {
        let count = count.min(self.len().saturating_sub(offset));
        match self {
            Self::Pattern(seed) => payload(offset, count, seed),
            Self::Bytes(bytes) => bytes.get(offset..offset + count).unwrap_or_default().to_vec(),
        }
    }
}

fn file_at(path: &str) -> Option<FixtureFile> {
    Some(match path {
        "/DCIM/Synthetic-A/SAMPLE_001.MOV" => FixtureFile::Pattern(0),
        "/DCIM/Synthetic-B/SAMPLE_001.MOV" => FixtureFile::Pattern(17),
        "/DCIM/Synthetic-A/PORTRAIT.JPG" => FixtureFile::Bytes(JPEG),
        "/DCIM/Synthetic-B/LANDSCAPE.PNG" => FixtureFile::Bytes(PNG),
        "/DCIM/Synthetic-B/DAMAGED.JPG" => FixtureFile::Bytes(b"Synthetic invalid JPEG"),
        "/DCIM/Synthetic-B/SAMPLE.HEIC" => FixtureFile::Bytes(b"Synthetic HEIC placeholder only"),
        "/DCIM/Synthetic-Live/LIVE-STILL.JPG" | "/DCIM/Synthetic-Live/DUPLICATE.JPG" => FixtureFile::Bytes(LIVE_JPEG),
        "/DCIM/Synthetic-Live/LIVE-MOTION.MOV" | "/DCIM/Synthetic-Live/OFFLINE.MOV" => FixtureFile::Bytes(LIVE_MOV),
        "/DCIM/Synthetic-Live/LIVE-STILL.MOV" => FixtureFile::Bytes(UNMATCHED_MOV),
        "/DCIM/Synthetic-HEIC/HEIC-STILL.HEIC" | "/DCIM/Synthetic-HEIC/HEIC-DUPLICATE.HEIC" => FixtureFile::Bytes(LIVE_HEIC),
        "/DCIM/Synthetic-HEIC/HEIC-NO-ID.HEIC" => FixtureFile::Bytes(LIVE_HEIC_NO_ID),
        "/DCIM/Synthetic-HEIC/HEIC-MOTION.MOV" => FixtureFile::Bytes(UNMATCHED_MOV),
        "/DCIM/Synthetic-HEIC/HEIC-STILL.MOV" => FixtureFile::Bytes(LIVE_MOV),
        _ => return None,
    })
}

async fn serve(mut peer: DuplexStream, _fault: Fault) -> std::io::Result<()> {
    let mut opened = None;
    let mut offline = false;
    loop {
        let mut header = [0u8; 40];
        peer.read_exact(&mut header).await?;
        let n = |offset: usize| u64::from_le_bytes(header[offset..offset + 8].try_into().unwrap());
        let size = n(8).checked_sub(40).filter(|size| *size <= 512).ok_or(std::io::ErrorKind::InvalidData)?;
        let mut args = vec![0; size as usize];
        peer.read_exact(&mut args).await?;
        let path = |from: usize| String::from_utf8_lossy(&args[from..]).trim_end_matches('\0').to_owned();
        let value = |from: usize| u64::from_le_bytes(args[from..from + 8].try_into().unwrap());
        let (op, prefix, data) = match n(32) {
            3 => match path(0).as_str() {
                "/DCIM" => (2u64, vec![], b"Synthetic-A\0Synthetic-B\0Synthetic-Live\0Synthetic-HEIC\0".to_vec()),
                "/DCIM/Synthetic-A" => (2, vec![], b"SAMPLE_001.MOV\0PORTRAIT.JPG\0".to_vec()),
                "/DCIM/Synthetic-B" => (2, vec![], b"SAMPLE_001.MOV\0LANDSCAPE.PNG\0DAMAGED.JPG\0SAMPLE.HEIC\0".to_vec()),
                "/DCIM/Synthetic-Live" =>
                    (2, vec![], b"LIVE-STILL.JPG\0LIVE-MOTION.MOV\0LIVE-STILL.MOV\0DUPLICATE.JPG\0OFFLINE.MOV\0".to_vec()),
                "/DCIM/Synthetic-HEIC" =>
                    (2, vec![], b"HEIC-STILL.HEIC\0HEIC-DUPLICATE.HEIC\0HEIC-NO-ID.HEIC\0HEIC-MOTION.MOV\0HEIC-STILL.MOV\0".to_vec()),
                _ => (1, 8_u64.to_le_bytes().to_vec(), vec![]),
            },
            10 => {
                let path = path(0);
                match path.as_str() {
                    "/DCIM" | "/DCIM/Synthetic-A" | "/DCIM/Synthetic-B" | "/DCIM/Synthetic-Live" | "/DCIM/Synthetic-HEIC" =>
                        (2, vec![], b"st_ifmt\0S_IFDIR\0".to_vec()),
                    _ => match file_at(&path) {
                        Some(file) => (2, vec![], format!("st_ifmt\0S_IFREG\0st_size\0{}\0st_mtime\0000\0", file.len()).into_bytes()),
                        None => (1, 8_u64.to_le_bytes().to_vec(), vec![]),
                    },
                }
            }
            13 if args.len() >= 9 && value(0) == 1 => {
                let path = path(8);
                offline = path == "/DCIM/Synthetic-Live/OFFLINE.MOV";
                opened = file_at(&path);
                if opened.is_none() { return Err(std::io::ErrorKind::InvalidData.into()); }
                (14, 1_u64.to_le_bytes().to_vec(), vec![])
            }
            39 if args.len() == 24 && value(0) == 1 && opened.is_some() => {
                let count = value(8) as usize;
                let offset = value(16) as usize;
                if count > crate::media_export::CHUNK_BYTES { return Err(std::io::ErrorKind::InvalidData.into()); }
                if offset > 0 && offline { return Ok(()); }
                #[cfg(test)]
                if offset > 0 && _fault == Fault::Disconnect { return Ok(()); }
                #[cfg(test)]
                if offset > 0 && _fault == Fault::ShortRead {
                    send(&mut peer, header, 2, &[], &[]).await?;
                    continue;
                }
                #[cfg(not(test))]
                tokio::time::sleep(Duration::from_millis(65)).await;
                (2, vec![], opened.unwrap().chunk(offset, count))
            }
            20 if args.len() == 8 && value(0) == 1 => {
                opened = None;
                (1, 0_u64.to_le_bytes().to_vec(), vec![])
            }
            _ => return Err(std::io::ErrorKind::InvalidData.into()),
        };
        send(&mut peer, header, op, &prefix, &data).await?;
    }
}

async fn send(peer: &mut DuplexStream, mut header: [u8; 40], op: u64, prefix: &[u8], data: &[u8]) -> std::io::Result<()> {
    header[8..16].copy_from_slice(&(40 + prefix.len() as u64 + data.len() as u64).to_le_bytes());
    header[16..24].copy_from_slice(&(40 + prefix.len() as u64).to_le_bytes());
    header[32..40].copy_from_slice(&op.to_le_bytes());
    peer.write_all(&header).await?;
    peer.write_all(prefix).await?;
    peer.write_all(data).await
}

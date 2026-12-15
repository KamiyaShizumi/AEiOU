// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::BTreeMap, io::SeekFrom, time::Duration};

use ios_core::services::afc::AfcClient;
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::{
    fs,
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite},
    time::timeout,
};
use uuid::Uuid;

use crate::{
    Desktop,
    live_photo_format::{JPEG_LIMIT, META_LIMIT, atom_header, heic::{self, ExifLocation}, jpeg_id, movie_meta_id},
    media_export::{Cancellation, ExportError, check_original},
    photo_index::{DCIM, MediaEntry, open_for_desktop, safe_segment},
};

const MAX_CANDIDATES: usize = 8;
const MAX_ATOM_HEADERS: usize = 40;
pub(crate) const CHECK_WAIT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pair { photo: usize, video: usize }

#[derive(Deserialize)]
pub(crate) struct PairSelection { pub(crate) candidates: Vec<usize>, pub(crate) pair: Pair }

impl Pair {
    pub(crate) fn indices(self) -> [usize; 2] { [self.photo, self.video] }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status { Matched, NoMatch, Ambiguous, Insufficient, Unsupported }

#[derive(Debug, Serialize)]
pub(crate) struct PairCheck {
    entries: Vec<(usize, Status)>,
    pairs: Vec<Pair>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind { Jpeg, Heic, Movie }

fn format(entry: &MediaEntry) -> Option<Kind> {
    match entry.name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some(Kind::Jpeg),
        "heic" | "heif" => Some(Kind::Heic),
        "mov" => Some(Kind::Movie),
        _ => None,
    }
}

pub(crate) fn check_count(ids: &[usize]) -> Result<(), ExportError> {
    if (2..=MAX_CANDIDATES).contains(&ids.len()) { Ok(()) } else { Err(ExportError::InvalidSelection) }
}

#[tauri::command]
pub(crate) async fn check_live_photos(
    desktop: State<'_, Desktop>, device_id: String, scan_id: Uuid, entries: Vec<usize>,
) -> Result<PairCheck, ExportError> {
    if desktop.photo_preview && !desktop.media_audit { return Err(ExportError::Unavailable); }
    check_count(&entries)?;
    let _scan = desktop.devices.try_lock_scan().ok_or(ExportError::TaskInProgress)?;
    let candidates = desktop.media_exports.selected(&device_id, scan_id, &entries)?;
    let result = timeout(CHECK_WAIT, async {
        let mut client = open_for_desktop(&desktop, &device_id).await?;
        inspect(&mut client, &entries, &candidates, &Cancellation::default()).await
    }).await.map_err(|_| ExportError::PairTimedOut)??;
    if !desktop.media_audit { desktop.devices.details_target(&device_id)?; }
    desktop.media_exports.check_scan(&device_id, scan_id)?;
    Ok(result.check)
}

pub(crate) async fn confirm<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, selection: &PairSelection, candidates: &[MediaEntry], cancel: &Cancellation,
) -> Result<Uuid, ExportError> {
    let result = timeout(CHECK_WAIT, inspect(client, &selection.candidates, candidates, cancel))
        .await.map_err(|_| ExportError::PairTimedOut)??;
    result.matches.into_iter().find_map(|(pair, id)| (pair == selection.pair).then_some(id))
        .ok_or(ExportError::PairChanged)
}

struct Inspection { check: PairCheck, matches: Vec<(Pair, Uuid)> }

fn classify(records: &[(usize, Option<Kind>, Option<Uuid>)]) -> Inspection {
    let mut groups: BTreeMap<Uuid, Vec<(usize, Kind)>> = BTreeMap::new();
    for &(id, kind, key) in records {
        if let (Some(kind), Some(key)) = (kind, key) { groups.entry(key).or_default().push((id, kind)); }
    }
    let mut outcomes = BTreeMap::new();
    let mut matches = Vec::new();
    for (key, group) in groups {
        let photos: Vec<_> = group.iter().filter(|(_, kind)| *kind != Kind::Movie).collect();
        let videos: Vec<_> = group.iter().filter(|(_, kind)| *kind == Kind::Movie).collect();
        let status = match (photos.as_slice(), videos.as_slice()) {
            ([photo], [video]) => {
                matches.push((Pair { photo: photo.0, video: video.0 }, key));
                Status::Matched
            }
            _ if photos.len() > 1 || videos.len() > 1 => Status::Ambiguous,
            _ => Status::NoMatch,
        };
        for (id, _) in group { outcomes.insert(id, status); }
    }
    matches.sort_unstable_by_key(|(pair, _)| pair.photo);
    let entries = records.iter().map(|(id, kind, _)| (*id,
        outcomes.get(id).copied().unwrap_or(if kind.is_some() { Status::Insufficient } else { Status::Unsupported })
    )).collect();
    Inspection { check: PairCheck { entries, pairs: matches.iter().map(|(pair, _)| *pair).collect() }, matches }
}

async fn inspect<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, ids: &[usize], candidates: &[MediaEntry], cancel: &Cancellation,
) -> Result<Inspection, ExportError> {
    let mut records = Vec::with_capacity(ids.len());
    for (&id, entry) in ids.iter().zip(candidates) {
        cancel.check()?;
        let kind = format(entry);
        let key = match kind {
            Some(kind) => remote_id(client, entry, kind, cancel).await?,
            None => None,
        };
        records.push((id, kind, key));
    }
    Ok(classify(&records))
}

async fn remote_id<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, entry: &MediaEntry, kind: Kind, cancel: &Cancellation,
) -> Result<Option<Uuid>, ExportError> {
    if !safe_segment(&entry.folder) || entry.folder.starts_with('.')
        || !safe_segment(&entry.name) || entry.name.starts_with('.')
    {
        return Err(ExportError::InvalidSelection);
    }
    let folder = format!("{DCIM}/{}", entry.folder);
    let path = format!("{folder}/{}", entry.name);
    let before = check_original(client, &folder, &path, entry.bytes, cancel).await?;
    let fd = cancel.afc(client.open_file(&path, AfcClient::<S>::FILE_MODE_READ_ONLY)).await?;
    let result = read_id(&mut Remote { client, fd, cancel }, entry.bytes, kind).await?;
    cancel.afc(client.close_file(fd)).await?;
    let after = check_original(client, &folder, &path, entry.bytes, cancel).await?;
    if ["st_mtime", "st_ino"].iter().any(|key| before.raw.get(*key) != after.raw.get(*key)) {
        return Err(ExportError::SourceChanged);
    }
    Ok(result)
}

pub(crate) async fn verify_copy(
    file: &mut fs::File, bytes: u64, entry: &MediaEntry, expected: Uuid,
) -> Result<(), ExportError> {
    let kind = format(entry).ok_or(ExportError::PairChanged)?;
    if read_id(file, bytes, kind).await? != Some(expected) { return Err(ExportError::PairChanged); }
    Ok(())
}

trait ReadAt {
    async fn read_at(&mut self, offset: u64, count: usize) -> Result<Option<Vec<u8>>, ExportError>;
}

struct Remote<'a, S> { client: &'a mut AfcClient<S>, fd: u64, cancel: &'a Cancellation }

impl<S: AsyncRead + AsyncWrite + Unpin> ReadAt for Remote<'_, S> {
    async fn read_at(&mut self, offset: u64, count: usize) -> Result<Option<Vec<u8>>, ExportError> {
        let bytes = self.cancel.afc(self.client.pread(self.fd, count as u64, offset)).await?;
        Ok((bytes.len() == count).then(|| bytes.to_vec()))
    }
}

impl ReadAt for fs::File {
    async fn read_at(&mut self, offset: u64, count: usize) -> Result<Option<Vec<u8>>, ExportError> {
        self.seek(SeekFrom::Start(offset)).await?;
        let mut bytes = vec![0; count];
        self.read_exact(&mut bytes).await?;
        Ok(Some(bytes))
    }
}

async fn read_id(input: &mut impl ReadAt, length: u64, kind: Kind) -> Result<Option<Uuid>, ExportError> {
    if length < 8 { return Ok(None); }
    match kind {
        Kind::Jpeg => {
            let count = length.min(JPEG_LIMIT as u64) as usize;
            Ok(input.read_at(0, count).await?.as_deref().and_then(jpeg_id))
        }
        Kind::Movie => movie_id(input, length).await,
        Kind::Heic => heic_id(input, length).await,
    }
}

#[derive(Clone, Copy)]
enum Container { File, Movie, UserData }

async fn movie_id(input: &mut impl ReadAt, length: u64) -> Result<Option<Uuid>, ExportError> {
    let mut windows = vec![(0_u64, length, Container::File)];
    let mut movie = false;
    let mut meta = None;
    let mut headers = 0;
    while let Some((mut offset, end, container)) = windows.pop() {
        while offset < end {
            headers += 1;
            if headers > MAX_ATOM_HEADERS { return Ok(None); }
            let Some((size, header, kind)) = read_atom(input, offset, end).await? else { return Ok(None); };
            let payload = offset + header;
            let next = offset + size;
            match (container, &kind) {
                (Container::File, b"moov") => {
                    if movie { return Ok(None); }
                    movie = true;
                    windows.push((payload, next, Container::Movie));
                }
                (Container::Movie, b"udta") => windows.push((payload, next, Container::UserData)),
                (Container::Movie | Container::UserData, b"meta") => {
                    if meta.replace((payload, size - header)).is_some() { return Ok(None); }
                }
                _ => {}
            }
            offset = next;
        }
    }
    let Some((offset, count)) = meta.filter(|(_, size)| *size <= META_LIMIT as u64) else { return Ok(None); };
    Ok(input.read_at(offset, count as usize).await?.as_deref().and_then(movie_meta_id))
}

async fn read_atom(
    input: &mut impl ReadAt, offset: u64, end: u64,
) -> Result<Option<(u64, u64, [u8; 4])>, ExportError> {
    if end - offset < 8 { return Ok(None); }
    let Some(mut raw) = input.read_at(offset, 8).await? else { return Ok(None); };
    if raw[..4] == [0, 0, 0, 1] {
        if end - offset < 16 { return Ok(None); }
        let Some(extra) = input.read_at(offset + 8, 8).await? else { return Ok(None); };
        raw.extend(extra);
    }
    Ok(atom_header(&raw, end - offset))
}

async fn heic_id(input: &mut impl ReadAt, length: u64) -> Result<Option<Uuid>, ExportError> {
    let mut offset = 0;
    let mut brands = false;
    let mut metadata = None;
    let mut media = Vec::new();
    let mut headers = 0;
    while offset < length {
        headers += 1;
        if headers > MAX_ATOM_HEADERS { return Ok(None); }
        let Some((size, header, kind)) = read_atom(input, offset, length).await? else { return Ok(None); };
        let payload = offset + header;
        let end = offset + size;
        let count = size - header;
        match &kind {
            b"ftyp" => {
                if brands || !(8..=256).contains(&count) { return Ok(None); }
                let Some(bytes) = input.read_at(payload, count as usize).await? else { return Ok(None); };
                if !heic::has_heic_brand(&bytes) { return Ok(None); }
                brands = true;
            }
            b"meta" => {
                if metadata.replace((payload, count)).is_some() { return Ok(None); }
            }
            b"mdat" => media.push(payload..end),
            _ => {}
        }
        offset = end;
    }
    let Some((offset, count)) = metadata.filter(|(_, count)| brands && (4..=META_LIMIT as u64).contains(count))
        else { return Ok(None); };
    let Some(bytes) = input.read_at(offset, count as usize).await? else { return Ok(None); };
    let Some(location) = heic::exif_location(&bytes) else { return Ok(None); };
    let exif = match location {
        ExifLocation::Inline(bytes) => bytes,
        ExifLocation::File(extents) => {
            if !extents.iter().all(|extent| media.iter().any(|area| area.start <= extent.start && extent.end <= area.end)) {
                return Ok(None);
            }
            let mut exif = Vec::new();
            for extent in extents {
                let Some(bytes) = input.read_at(extent.start, (extent.end - extent.start) as usize).await?
                    else { return Ok(None); };
                exif.extend_from_slice(&bytes);
            }
            exif
        }
    };
    Ok(heic::asset_id(&exif))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_fixture::{self, Fault, LIVE_JPEG, LIVE_MOV, UNMATCHED_MOV};

    fn entry(name: &str, bytes: usize) -> MediaEntry {
        MediaEntry { folder: "Synthetic-Live".into(), name: name.into(), bytes: bytes as u64 }
    }

    fn candidates() -> [MediaEntry; 4] {
        [
            entry("LIVE-STILL.JPG", LIVE_JPEG.len()),
            entry("LIVE-MOTION.MOV", LIVE_MOV.len()),
            entry("LIVE-STILL.MOV", UNMATCHED_MOV.len()),
            entry("DUPLICATE.JPG", LIVE_JPEG.len()),
        ]
    }

    #[tokio::test]
    async fn matches_different_names_and_rejects_same_names_and_collisions() {
        let files = candidates();
        let mut client = media_fixture::client(Fault::None);
        let cancel = Cancellation::default();
        let result = inspect(&mut client, &[0, 1, 2], &files[..3], &cancel).await.unwrap();
        assert_eq!(result.check.entries, [(0, Status::Matched), (1, Status::Matched), (2, Status::NoMatch)]);
        assert_eq!(result.check.pairs, [Pair { photo: 0, video: 1 }]);

        let result = inspect(&mut client, &[0, 1, 2, 3], &files, &cancel).await.unwrap();
        assert_eq!(result.check.entries,
            [(0, Status::Ambiguous), (1, Status::Ambiguous), (2, Status::NoMatch), (3, Status::Ambiguous)]);
        assert!(result.check.pairs.is_empty());

        let requested = PairSelection { candidates: vec![0, 2], pair: Pair { photo: 0, video: 2 } };
        assert_eq!(confirm(&mut client, &requested, &[files[0].clone(), files[2].clone()], &cancel).await,
            Err(ExportError::PairChanged));
    }

    #[tokio::test]
    async fn handles_bad_files_disconnects_and_scope() {
        let files = candidates();
        let cancel = Cancellation::default();
        let mut client = media_fixture::client(Fault::None);
        let missing = MediaEntry { folder: "Synthetic-B".into(), name: "DAMAGED.JPG".into(), bytes: 22 };
        let unsupported = entry("FAKE.PNG", 0);
        let checked = inspect(&mut client, &[0, 1], &[missing, unsupported], &cancel).await.unwrap();
        assert_eq!(checked.check.entries, [(0, Status::Insufficient), (1, Status::Unsupported)]);

        let mut escaped = files[0].clone();
        escaped.folder = "..".into();
        assert_eq!(remote_id(&mut client, &escaped, Kind::Jpeg, &cancel).await, Err(ExportError::InvalidSelection));
        assert_eq!(check_count(&[0; 9]), Err(ExportError::InvalidSelection));

        let mut client = media_fixture::client(Fault::Disconnect);
        assert_eq!(remote_id(&mut client, &files[1], Kind::Movie, &cancel).await, Err(ExportError::DeviceDisconnected));
    }

    #[tokio::test]
    async fn a_heic_pairs_only_with_a_unique_matching_movie() {
        use media_fixture::{LIVE_HEIC, LIVE_HEIC_NO_ID};
        let names = [
            ("HEIC-STILL.HEIC", LIVE_HEIC),
            ("HEIC-MOTION.MOV", UNMATCHED_MOV),
            ("HEIC-STILL.MOV", LIVE_MOV),
            ("HEIC-NO-ID.HEIC", LIVE_HEIC_NO_ID),
            ("HEIC-DUPLICATE.HEIC", LIVE_HEIC),
        ];
        let files = names.map(|(name, bytes)| MediaEntry {
            folder: "Synthetic-HEIC".into(), name: name.into(), bytes: bytes.len() as u64,
        });
        let mut client = media_fixture::client(Fault::None);
        let cancel = Cancellation::default();
        let checked = inspect(&mut client, &[0, 1, 2, 3], &files[..4], &cancel).await.unwrap();
        assert_eq!(checked.check.entries, [(0, Status::Matched), (1, Status::Matched),
            (2, Status::NoMatch), (3, Status::Insufficient)]);
        assert_eq!(checked.check.pairs, [Pair { photo: 0, video: 1 }]);
        let checked = inspect(&mut client, &[0, 1, 2, 3, 4], &files, &cancel).await.unwrap();
        assert_eq!(checked.check.entries[0], (0, Status::Ambiguous));
        assert_eq!(checked.check.entries[4], (4, Status::Ambiguous));
        assert!(checked.check.pairs.is_empty());
        let id = Some(Uuid::new_v4());
        assert!(classify(&[(0, Some(Kind::Heic), id), (1, Some(Kind::Movie), id), (2, Some(Kind::Jpeg), id)])
            .check.pairs.is_empty());
    }

    #[tokio::test]
    async fn heic_requires_the_primary_image_reference_and_bounded_exif_offsets() {
        async fn read(bytes: &[u8]) -> Option<Uuid> {
            let mut source = Memory { data: bytes, read: 0, requests: 0 };
            let result = heic_id(&mut source, bytes.len() as u64).await.unwrap();
            assert!(source.requests <= 12);
            result
        }
        let sample = media_fixture::LIVE_HEIC;
        assert_eq!(read(sample).await, Some(Uuid::parse_str("6038da74-ab56-408d-8d50-84d691584158").unwrap()));
        assert_eq!(read(media_fixture::LIVE_HEIC_NO_ID).await, None);
        let find = |tag: &[u8]| sample.windows(tag.len()).position(|bytes| bytes == tag).unwrap();

        let mut wrong_reference = sample.to_vec();
        let cdsc = find(b"cdsc");
        wrong_reference[cdsc + 8..cdsc + 10].copy_from_slice(&2_u16.to_be_bytes());
        assert_eq!(read(&wrong_reference).await, None);

        let mut wrong_tiff = sample.to_vec();
        let offset = find(b"Exif\0\0MM") - 4;
        wrong_tiff[offset..offset + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(read(&wrong_tiff).await, None);

        let mut wrong_extent = sample.to_vec();
        let offset = find(b"iloc") + 32;
        wrong_extent[offset..offset + 4].copy_from_slice(&0_u32.to_be_bytes());
        assert_eq!(read(&wrong_extent).await, None);

        let mut duplicate_meta = sample.to_vec();
        let start = find(b"meta") - 4;
        let size = u32::from_be_bytes(sample[start..start + 4].try_into().unwrap()) as usize;
        duplicate_meta.extend_from_slice(&sample[start..start + size]);
        assert_eq!(read(&duplicate_meta).await, None);
    }


    struct Memory<'a> { data: &'a [u8], read: usize, requests: usize }

    impl ReadAt for Memory<'_> {
        async fn read_at(&mut self, offset: u64, count: usize) -> Result<Option<Vec<u8>>, ExportError> {
            self.read += count;
            self.requests += 1;
            let offset = offset as usize;
            Ok(self.data.get(offset..offset + count).map(<[u8]>::to_vec))
        }
    }

    #[tokio::test]
    async fn skips_movie_media_bytes_and_bounds_malformed_headers() {
        let mut source = Memory { data: LIVE_MOV, read: 0, requests: 0 };
        assert_eq!(movie_id(&mut source, LIVE_MOV.len() as u64).await.unwrap(), jpeg_id(LIVE_JPEG));
        assert!(source.read < 1024);
        assert!(source.requests < 20);

        let mut malformed = Vec::new();
        for _ in 0..100 { malformed.extend(b"\x00\x00\x00\x08free"); }
        let mut source = Memory { data: &malformed, read: 0, requests: 0 };
        assert_eq!(movie_id(&mut source, malformed.len() as u64).await.unwrap(), None);
        assert_eq!(source.requests, MAX_ATOM_HEADERS);

        for truncated in [0, 1, 7, 15, LIVE_MOV.len() - 1] {
            let mut source = Memory { data: &LIVE_MOV[..truncated], read: 0, requests: 0 };
            assert_eq!(read_id(&mut source, truncated as u64, Kind::Movie).await.unwrap(), None);
        }
    }

    #[test]
    fn requires_a_unique_structured_jpeg_identifier() {
        assert!(jpeg_id(LIVE_JPEG).is_some());
        assert_eq!(jpeg_id(media_fixture::JPEG), None);
        let exif = LIVE_JPEG.windows(6).position(|bytes| bytes == b"Exif\0\0").unwrap();
        let start = exif - 4;
        let size = u16::from_be_bytes(LIVE_JPEG[start + 2..start + 4].try_into().unwrap()) as usize;
        let mut duplicate = LIVE_JPEG.to_vec();
        duplicate.splice(start..start, LIVE_JPEG[start..start + 2 + size].iter().copied());
        assert_eq!(jpeg_id(&duplicate), None);
        let mut malformed = LIVE_JPEG.to_vec();
        let note = malformed.windows(9).position(|bytes| bytes == b"Apple iOS").unwrap();
        malformed[note + 24..note + 28].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(jpeg_id(&malformed), None);
    }
}

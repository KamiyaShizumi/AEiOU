// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::{BTreeMap, BTreeSet}, ops::Range};

use uuid::Uuid;

use super::{META_LIMIT, atoms, be32, child, exif_id};

pub(crate) mod preview;

const MAX_ITEMS: usize = 512;
const MAX_EXIF_EXTENTS: usize = 4;

pub(crate) fn has_heic_brand(bytes: &[u8]) -> bool {
    if bytes.len() < 8 || bytes.len() % 4 != 0 { return false; }
    let heic = |brand: &[u8]| matches!(brand, b"heic" | b"heix" | b"hevc" | b"hevx");
    heic(&bytes[..4]) || bytes[8..].chunks_exact(4).any(heic)
}

pub(crate) enum ExifLocation {
    File(Vec<Range<u64>>),
    Inline(Vec<u8>),
}

pub(crate) fn exif_location(meta: &[u8]) -> Option<ExifLocation> {
    let boxes = atoms(meta.strip_prefix(&[0; 4])?)?;
    let handler = child(&boxes, *b"hdlr")?.strip_prefix(&[0; 4])?;
    if handler.get(4..8)? != b"pict" { return None; }
    let primary_id = primary_item(child(&boxes, *b"pitm")?)?;
    let items = item_types(child(&boxes, *b"iinf")?)?;
    if !matches!(items.get(&primary_id)?, b"hvc1" | b"hev1" | b"grid" | b"iden") { return None; }
    let exif = exif_reference(child(&boxes, *b"iref")?, primary_id, &items)?;
    let (method, extents) = item_location(child(&boxes, *b"iloc")?, primary_id, exif, None)?;
    match method {
        0 => Some(ExifLocation::File(extents)),
        1 => {
            let data = child(&boxes, *b"idat")?;
            let mut exif = Vec::new();
            for extent in extents {
                let start = usize::try_from(extent.start).ok()?;
                let end = usize::try_from(extent.end).ok()?;
                exif.extend_from_slice(data.get(start..end)?);
            }
            Some(ExifLocation::Inline(exif))
        }
        _ => None,
    }
}

pub(crate) fn asset_id(exif: &[u8]) -> Option<Uuid> {
    let offset = usize::try_from(be32(exif)?).ok()?;
    exif_id(exif.get(4usize.checked_add(offset)?..)?)
}

fn item_types(bytes: &[u8]) -> Option<BTreeMap<u64, [u8; 4]>> {
    let (version, mut payload) = full(bytes, 1)?;
    let count = payload.number(id_width(version))?;
    let entries = atoms(payload.0)?;
    if entries.len() as u64 != count { return None; }
    let mut items = BTreeMap::new();
    for (kind, body) in entries {
        if kind != *b"infe" { return None; }
        let mut header = Bytes(body);
        let version = header.number(1)?;
        let flags = header.number(3)?;
        if !matches!(version, 2 | 3) || flags > 1 { return None; }
        let id = header.number(id_width((version - 2) as u8))?;
        let protection = header.number(2)?;
        let mut kind: [u8; 4] = header.take(4)?.try_into().ok()?;
        if id == 0 || !header.0.contains(&0) { return None; }
        if protection != 0 { kind = *b"\0\0\0\0"; }
        if items.insert(id, kind).is_some() { return None; }
    }
    Some(items)
}

fn primary_item(bytes: &[u8]) -> Option<u64> {
    let (version, mut primary) = full(bytes, 1)?;
    let id = primary.number(id_width(version))?;
    (id != 0 && primary.is_empty()).then_some(id)
}

fn exif_reference(bytes: &[u8], primary: u64, items: &BTreeMap<u64, [u8; 4]>) -> Option<u64> {
    let (version, payload) = full(bytes, 1)?;
    let width = id_width(version);
    let mut selected = None;
    for (kind, body) in atoms(payload.0)? {
        if kind != *b"cdsc" { continue; }
        let mut reference = Bytes(body);
        let from = reference.number(width)?;
        let count = reference.number(2)? as usize;
        if count > MAX_ITEMS || count * width != reference.0.len() { return None; }
        if items.get(&from) != Some(b"Exif") { continue; }
        let matches = reference.0.chunks_exact(width)
            .filter(|item| Bytes(item).number(width) == Some(primary)).count();
        if matches > 1 || (matches == 1 && selected.replace(from).is_some()) { return None; }
    }
    selected
}

fn item_location(
    bytes: &[u8], primary: u64, target: u64, local_thumbnail_limit: Option<u64>,
) -> Option<(u64, Vec<Range<u64>>)> {
    let (version, mut payload) = full(bytes, 2)?;
    let sizes = payload.take(2)?;
    let [offset, length, base, index] = [sizes[0] >> 4, sizes[0] & 15, sizes[1] >> 4, sizes[1] & 15]
        .map(usize::from);
    if [offset, length, base, index].iter().any(|&width| !matches!(width, 0 | 4 | 8))
        || (version == 0 && index != 0)
    {
        return None;
    }

    let width = if version < 2 { 2 } else { 4 };
    let count = payload.number(width)? as usize;
    if count > MAX_ITEMS { return None; }
    let mut ids = BTreeSet::new();
    let mut selected = None;
    for _ in 0..count {
        let id = payload.number(width)?;
        if id == 0 || !ids.insert(id) { return None; }
        let method = if version == 0 { 0 } else { payload.number(2)? };
        let data_reference = payload.number(2)?;
        let base_offset = payload.number(base)?;
        let extents = payload.number(2)? as usize;
        if extents > MAX_ITEMS { return None; }
        if local_thumbnail_limit.is_some() && (method > 1 || data_reference != 0) { return None; }
        if id != target {
            payload.take(extents * (index + offset + length))?;
            continue;
        }
        if method > 1 || data_reference != 0 || !(1..=MAX_EXIF_EXTENTS).contains(&extents) {
            return None;
        }
        let mut ranges: Vec<Range<u64>> = Vec::with_capacity(extents);
        let mut total = 0_u64;
        for _ in 0..extents {
            if payload.number(index)? != 0 { return None; }
            let start = base_offset.checked_add(payload.number(offset)?)?;
            let len = payload.number(length)?;
            total = total.checked_add(len)?;
            let end = start.checked_add(len)?;
            if len == 0 || total > local_thumbnail_limit.unwrap_or(META_LIMIT as u64)
                || ranges.iter().any(|r| start < r.end && r.start < end)
            {
                return None;
            }
            ranges.push(start..end);
        }
        selected = Some((method, ranges));
    }
    if !payload.is_empty() || !ids.contains(&primary) { return None; }
    selected
}

fn full(bytes: &[u8], max_version: u8) -> Option<(u8, Bytes<'_>)> {
    let (&version, rest) = bytes.split_first()?;
    if version > max_version { return None; }
    Some((version, Bytes(rest.strip_prefix(&[0; 3])?)))
}

fn id_width(version: u8) -> usize { if version == 0 { 2 } else { 4 } }

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(len)?;
        self.0 = tail;
        Some(head)
    }

    fn number(&mut self, len: usize) -> Option<u64> {
        Some(self.take(len)?.iter().fold(0, |value, &byte| (value << 8) | u64::from(byte)))
    }

    fn is_empty(&self) -> bool { self.0.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(kind: [u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut result = ((8 + bytes.len()) as u32).to_be_bytes().to_vec();
        result.extend_from_slice(&kind);
        result.extend_from_slice(bytes);
        result
    }

    #[test]
    fn assembles_multiple_local_idat_extents_in_declared_order() {
        let original = crate::media_fixture::LIVE_HEIC;
        let file = atoms(original).unwrap();
        let base = child(&file, *b"meta").unwrap();
        let ExifLocation::File(ranges) = exif_location(base).unwrap() else { panic!("expected file extents"); };
        let range = &ranges[0];
        let exif = &original[range.start as usize..range.end as usize];
        let split = exif.len() / 2;
        let mut payload = exif[split..].to_vec();
        payload.extend_from_slice(&exif[..split]);
        let mut layout = vec![1, 0, 0, 0, 0x44, 0, 0, 2];
        for (item, method, entries) in [
            (1_u16, 0_u16, &[(0_u32, 1_u32)][..]),
            (2, 1, &[((exif.len() - split) as u32, split as u32), (0, (exif.len() - split) as u32)][..]),
        ] {
            for number in [item, method, 0, entries.len() as u16] {
                layout.extend_from_slice(&number.to_be_bytes());
            }
            for &(offset, count) in entries {
                layout.extend_from_slice(&offset.to_be_bytes());
                layout.extend_from_slice(&count.to_be_bytes());
            }
        }
        let mut meta = vec![0; 4];
        for (kind, value) in atoms(&base[4..]).unwrap() {
            meta.extend(atom(kind, if kind == *b"iloc" { &layout } else { value }));
        }
        meta.extend(atom(*b"idat", &payload));
        let ExifLocation::Inline(assembled) = exif_location(&meta).unwrap() else { panic!("expected inline Exif"); };
        assert_eq!(assembled, exif);
        assert!(asset_id(&assembled).is_some());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

use uuid::Uuid;

pub(super) mod heic;

pub(super) const CONTENT_KEY: &[u8] = b"com.apple.quicktime.content.identifier";
pub(super) const META_LIMIT: usize = 128 * 1024;
pub(super) const JPEG_LIMIT: usize = 256 * 1024;

pub(super) fn identifier(bytes: &[u8]) -> Option<Uuid> {
    let value = std::str::from_utf8(bytes).ok()?;
    let id = Uuid::parse_str(value).ok()?;
    (!id.is_nil() && id.hyphenated().to_string().eq_ignore_ascii_case(value)).then_some(id)
}

pub(super) fn jpeg_id(bytes: &[u8]) -> Option<Uuid> {
    let mut rest = bytes.strip_prefix(&[0xff, 0xd8])?;
    let mut exif = None;
    for _ in 0..256 {
        rest = rest.strip_prefix(&[0xff])?;
        while let Some(next) = rest.strip_prefix(&[0xff]) { rest = next; }
        let (&marker, tail) = rest.split_first()?;
        if marker == 0xda {
            let len = be16(tail)? as usize;
            return (len >= 6 && len <= tail.len()).then_some(exif).flatten().and_then(exif_id);
        }
        if !(0xc0..=0xfe).contains(&marker) || matches!(marker, 0xd0..=0xd9) { return None; }
        let len = be16(tail)? as usize;
        if len < 2 { return None; }
        let segment = tail.get(2..len)?;
        if marker == 0xe1 {
            if let Some(tiff) = segment.strip_prefix(b"Exif\0\0") {
                if exif.replace(tiff).is_some() { return None; }
            }
        }
        rest = tail.get(len..)?;
    }
    None
}

#[derive(Clone, Copy)]
enum Endian { Little, Big }

impl Endian {
    fn read(bytes: &[u8]) -> Option<Self> {
        match bytes.get(..2)? {
            b"II" => Some(Self::Little),
            b"MM" => Some(Self::Big),
            _ => None,
        }
    }

    fn short(self, bytes: &[u8]) -> Option<u16> {
        let array = bytes.get(..2)?.try_into().ok()?;
        Some(match self { Self::Little => u16::from_le_bytes(array), Self::Big => u16::from_be_bytes(array) })
    }

    fn long(self, bytes: &[u8]) -> Option<usize> {
        let array = bytes.get(..4)?.try_into().ok()?;
        let number = match self { Self::Little => u32::from_le_bytes(array), Self::Big => u32::from_be_bytes(array) };
        usize::try_from(number).ok()
    }

    fn field(self, bytes: &[u8], offset: usize, tag: u16) -> Option<&[u8]> {
        let remaining = bytes.get(offset..)?;
        let count = self.short(remaining)? as usize;
        if count > 512 { return None; }
        one(remaining.get(2..2 + count * 12)?.chunks_exact(12)
            .filter(|field| self.short(field) == Some(tag)))
    }

    fn field_value<'a>(self, bytes: &'a [u8], field: &'a [u8], format: u16) -> Option<&'a [u8]> {
        if self.short(field.get(2..)?)? != format { return None; }
        let len = self.long(field.get(4..)?)?;
        if len <= 4 { return field.get(8..8 + len); }
        let offset = self.long(field.get(8..)?)?;
        bytes.get(offset..offset.checked_add(len)?)
    }
}

fn exif_id(tiff: &[u8]) -> Option<Uuid> {
    let endian = Endian::read(tiff)?;
    if endian.short(tiff.get(2..)?)? != 42 { return None; }
    let main = endian.long(tiff.get(4..)?)?;
    let exif_pointer = endian.field(tiff, main, 0x8769)?;
    if endian.short(exif_pointer.get(2..)?)? != 4 || endian.long(exif_pointer.get(4..)?)? != 1 { return None; }
    let exif = endian.long(exif_pointer.get(8..)?)?;
    let note = endian.field_value(tiff, endian.field(tiff, exif, 0x927c)?, 7)?;
    let after = note.strip_prefix(b"Apple iOS\0\0\x01")?;
    let endian = Endian::read(after)?;
    let value = endian.field_value(note, endian.field(note, 14, 0x0011)?, 2)?;
    identifier(value.strip_suffix(&[0]).unwrap_or(value))
}

fn one<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

fn be16(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(..2)?.try_into().ok()?))
}

pub(super) fn be32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?))
}

/// Sizes include the atom header. An extended size is read only when indicated.
pub(super) fn atom_header(bytes: &[u8], remaining: u64) -> Option<(u64, u64, [u8; 4])> {
    let kind = bytes.get(4..8)?.try_into().ok()?;
    let (size, header) = match be32(bytes)? {
        0 => (remaining, 8),
        1 => (u64::from_be_bytes(bytes.get(8..16)?.try_into().ok()?), 16),
        size => (size.into(), 8),
    };
    (header <= size && size <= remaining).then_some((size, header, kind))
}

type Atom<'a> = ([u8; 4], &'a [u8]);

fn atoms(mut bytes: &[u8]) -> Option<Vec<Atom<'_>>> {
    let mut found = Vec::new();
    while !bytes.is_empty() {
        if found.len() == 512 || be32(bytes)? == 0 { return None; }
        let (size, header, kind) = atom_header(bytes, bytes.len() as u64)?;
        let (size, header) = (size as usize, header as usize);
        found.push((kind, bytes.get(header..size)?));
        bytes = bytes.get(size..)?;
    }
    Some(found)
}

fn child<'a>(atoms: &[Atom<'a>], kind: [u8; 4]) -> Option<&'a [u8]> {
    one(atoms.iter().filter_map(|(current, bytes)| (*current == kind).then_some(*bytes)))
}

pub(super) fn movie_meta_id(bytes: &[u8]) -> Option<Uuid> {
    // QuickTime meta has direct children. ISO variants prefix version and flags.
    let items = atoms(bytes.strip_prefix(&[0; 4]).unwrap_or(bytes))?;
    let handler = child(&items, *b"hdlr")?;
    if handler.get(..4)? != [0; 4] || handler.get(8..12)? != b"mdta" { return None; }
    let keys = child(&items, *b"keys")?.strip_prefix(&[0; 4])?;
    let count = be32(keys)? as usize;
    let keys = atoms(keys.get(4..)?)?;
    if keys.len() != count { return None; }
    let index = one(keys.iter().enumerate().filter_map(|(index, (namespace, name))|
        (namespace == b"mdta" && *name == CONTENT_KEY).then_some((index + 1) as u32)))?;
    let list = atoms(child(&items, *b"ilst")?)?;
    let values = atoms(child(&list, index.to_be_bytes())?)?;
    let metadata = child(&values, *b"data")?;
    if metadata.get(..4)? != [0, 0, 0, 1] || metadata.get(4..8)? != [0; 4] { return None; }
    identifier(metadata.get(8..)?)
}

// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Bytes, atoms, child, full, has_heic_brand, id_width, item_location, item_types, primary_item};

#[derive(Debug, PartialEq)]
pub(crate) enum PreviewError { Malformed, Unsupported }

pub(crate) struct Dimensions {
    pub(crate) display: (u32, u32),
    pub(crate) coded: (u32, u32),
    pub(crate) conversion_rotation: Option<u8>,
}

pub(crate) fn dimensions(data: &[u8]) -> Result<Dimensions, PreviewError> {
    use PreviewError::*;
    let root = atoms(data).ok_or(Malformed)?;
    if !child(&root, *b"ftyp").is_some_and(has_heic_brand)
        || root.iter().any(|(kind, _)| matches!(kind, b"moov" | b"moof"))
    {
        return Err(Unsupported);
    }
    let meta = child(&root, *b"meta").ok_or(Malformed)?;
    if meta.len() > super::META_LIMIT { return Err(Unsupported); }
    let boxes = atoms(meta.strip_prefix(&[0; 4]).ok_or(Malformed)?).ok_or(Malformed)?;
    let handler = child(&boxes, *b"hdlr").and_then(|value| value.get(..12)).ok_or(Malformed)?;
    if &handler[8..] != b"pict" || boxes.iter().any(|(kind, _)| kind == b"dinf") {
        return Err(Unsupported);
    }

    let primary = child(&boxes, *b"pitm").and_then(primary_item).ok_or(Malformed)?;
    let items = child(&boxes, *b"iinf").and_then(item_types).ok_or(Malformed)?;
    if items.get(&primary) != Some(b"hvc1")
        || items.iter().any(|(&id, kind)| id != primary && !matches!(kind, b"Exif" | b"mime"))
    {
        return Err(Unsupported);
    }

    let props = child(&boxes, *b"iprp").and_then(atoms).ok_or(Malformed)?;
    let Picture { display, config, rotation } = picture_properties(&props, primary).ok_or(Malformed)?;
    let (coded, length_width) = configuration(config).ok_or(Malformed)?;
    let (method, extents) = child(&boxes, *b"iloc")
        .and_then(|bytes| item_location(bytes, primary, primary, Some(data.len() as u64))).ok_or(Malformed)?;
    let [extent] = extents.as_slice() else { return Err(Unsupported); };
    if method != 0 { return Err(Unsupported); }
    let start = usize::try_from(extent.start).map_err(|_| Malformed)?;
    let end = usize::try_from(extent.end).map_err(|_| Malformed)?;
    if !root.iter().filter(|(kind, _)| kind == b"mdat").any(|(_, bytes)| {
        let base = bytes.as_ptr() as usize - data.as_ptr() as usize;
        start >= base && end <= base + bytes.len()
    }) {
        return Err(Malformed);
    }
    if !static_sample(data.get(start..end).ok_or(Malformed)?, length_width) { return Err(Malformed); }
    let conversion_rotation = if items.len() == 1 { rotation } else { None };
    Ok(Dimensions { display, coded, conversion_rotation })
}

struct Picture<'a> { display: (u32, u32), config: &'a [u8], rotation: Option<u8> }

fn picture_properties<'a>(props: &[([u8; 4], &'a [u8])], primary: u64)
    -> Option<Picture<'a>>
{
    let properties = atoms(child(props, *b"ipco")?)?;
    let mut table = Bytes(child(props, *b"ipma")?);
    let version = table.number(1)?;
    let flags = table.number(3)?;
    if version > 1 || flags > 1 { return None; }
    let count = table.number(4)?;
    if count > super::MAX_ITEMS as u64 { return None; }
    let width = 1 + flags as usize;
    let mut selected = false;
    let mut dimensions = None;
    let mut config = None;
    let mut rotation = Some(0);
    let mut rotation_seen = false;
    for _ in 0..count {
        let id = table.number(id_width(version as u8))?;
        let associations = table.number(1)? as usize;
        if id == primary && std::mem::replace(&mut selected, true) { return None; }
        for _ in 0..associations {
            let index = (table.number(width)? & if width == 1 { 0x7f } else { 0x7fff }) as usize;
            if id != primary || index == 0 { continue; }
            let (kind, value) = properties.get(index - 1)?;
            match kind {
                b"ispe" => {
                    let (_, mut fields) = full(value, 0)?;
                    let size = (fields.number(4)? as u32, fields.number(4)? as u32);
                    if !fields.is_empty() || dimensions.replace(size).is_some() { return None; }
                }
                b"hvcC" => {
                    if config.replace(*value).is_some() { return None; }
                }
                b"irot" if !rotation_seen => {
                    rotation_seen = true;
                    if rotation.is_some() {
                        rotation = match *value { [turn @ (0 | 1 | 3)] => Some(*turn), _ => None };
                    }
                }
                b"irot" | b"imir" | b"clap" => rotation = None,
                _ => {}
            }
        }
    }
    table.is_empty().then_some(Picture { display: dimensions?, config: config?, rotation })
}

fn configuration(data: &[u8]) -> Option<((u32, u32), usize)> {
    if data.first() != Some(&1) { return None; }
    let length_width = usize::from((data.get(21)? & 3) + 1);
    let arrays = *data.get(22)?;
    if arrays > 12 { return None; }
    let mut entries = Bytes(data.get(23..)?);
    let mut coded = None;
    for _ in 0..arrays {
        let kind = entries.number(1)? as u8 & 63;
        let count = entries.number(2)?;
        if count > 32 || !matches!(kind, 32..=34 | 39 | 40) { return None; }
        for _ in 0..count {
            let length = entries.number(2)? as usize;
            let nal = entries.take(length)?;
            if nal_type(nal)? != kind { return None; }
            if kind == 33 && coded.replace(sps_dimensions(nal.get(2..)?)?).is_some() { return None; }
        }
    }
    entries.is_empty().then_some((coded?, length_width))
}

fn nal_type(nal: &[u8]) -> Option<u8> {
    let header = nal.get(..2)?;
    if header[0] & 0x81 != 0 || header[1] >> 3 != 0 || header[1] & 7 == 0 { return None; }
    Some((header[0] >> 1) & 63)
}

fn static_sample(data: &[u8], length_width: usize) -> bool {
    let mut sample = Bytes(data);
    let mut picture = false;
    for _ in 0..512 {
        if sample.is_empty() { return picture; }
        let Some(kind) = sample.number(length_width)
            .and_then(|length| usize::try_from(length).ok())
            .and_then(|length| sample.take(length))
            .and_then(nal_type) else { return false; };
        // An hvc1 item gets its parameter sets from its checked configuration.
        if matches!(kind, 32..=34) { return false; }
        picture |= kind <= 31;
    }
    false
}

fn sps_dimensions(nal: &[u8]) -> Option<(u32, u32)> {
    if nal.len() > 8192 { return None; }
    let mut rbsp = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for (index, &byte) in nal.iter().enumerate() {
        if zeros == 2 && byte == 3 {
            if *nal.get(index + 1)? > 3 { return None; }
            zeros = 0;
            continue;
        }
        rbsp.push(byte);
        zeros = if byte == 0 { (zeros + 1).min(2) } else { 0 };
    }
    let mut bits = Bits { data: &rbsp, at: 0 };
    bits.skip(4)?;
    let sublayers = bits.number(3)? as usize;
    if sublayers > 6 { return None; }
    // SPS temporal nesting flag and general profile_tier_level.
    bits.skip(1 + 96)?;
    let flags: Vec<_> = (0..sublayers).map(|_| bits.number(2)).collect::<Option<_>>()?;
    if sublayers != 0 { bits.skip(2 * (8 - sublayers))?; }
    for flag in flags {
        if flag & 2 != 0 { bits.skip(88)?; }
        if flag & 1 != 0 { bits.skip(8)?; }
    }
    if bits.unsigned()? > 15 { return None; }
    match bits.unsigned()? {
        0..=2 => {}
        3 => bits.skip(1)?,
        _ => return None,
    }
    Some((bits.unsigned()?, bits.unsigned()?))
}

struct Bits<'a> { data: &'a [u8], at: usize }

impl Bits<'_> {
    fn skip(&mut self, count: usize) -> Option<()> {
        self.at = self.at.checked_add(count).filter(|end| *end <= self.data.len() * 8)?;
        Some(())
    }

    fn number(&mut self, count: usize) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            let byte = self.data.get(self.at / 8)?;
            value = (value << 1) | u32::from((byte >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Some(value)
    }

    fn unsigned(&mut self) -> Option<u32> {
        for zeros in 0..32 {
            if self.number(1)? == 1 {
                return Some(((1_u32 << zeros) - 1) + self.number(zeros)?);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_coded_dimensions_from_the_sps_without_a_pixel_decoder() {
        // Four VPS id bits, three sublayer bits, nesting, then general profile/level.
        let mut bits = vec![false; 8 + 96];
        let mut append_ue = |value: u32| {
            let code = value + 1;
            let width = (32 - code.leading_zeros()) as usize;
            bits.resize(bits.len() + width - 1, false);
            for shift in (0..width).rev() { bits.push(code & (1 << shift) != 0); }
        };
        for value in [0, 1, 16_000, 96] { append_ue(value); }
        bits.resize(bits.len().next_multiple_of(8), false);
        let nal: Vec<u8> = bits.chunks_exact(8)
            .map(|bits| bits.iter().fold(0, |byte, &bit| (byte << 1) | u8::from(bit)))
            .collect();
        assert_eq!(sps_dimensions(&nal), Some((16_000, 96)));
        assert_eq!(sps_dimensions(&nal[..13]), None);
    }
}

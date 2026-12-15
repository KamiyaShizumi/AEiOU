// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::BTreeMap, num::NonZeroU32};
use plist::{Dictionary, Value};
use ring::pbkdf2;
use rusqlite::{Connection, ffi};
use zeroize::Zeroizing;

use super::{Error, crypto::{self, Secret}};

pub(super) struct KeyBag<'a> {
    salt: &'a [u8],
    rounds: NonZeroU32,
    double_salt: &'a [u8],
    double_rounds: NonZeroU32,
    keys: BTreeMap<u32, &'a [u8; 40]>,
}

#[derive(Default)]
struct Class<'a> { id: Option<u32>, wrap: Option<u32>, key: Option<&'a [u8]> }

fn integer(value: &[u8]) -> Result<u32, Error> {
    Ok(u32::from_be_bytes(value.try_into().map_err(|_| Error::Damaged)?))
}

fn once<T>(slot: &mut Option<T>, value: T) -> Result<(), Error> {
    if slot.replace(value).is_some() { return Err(Error::Damaged); }
    Ok(())
}

fn class_key<'a>(keys: &mut BTreeMap<u32, &'a [u8; 40]>, class: Class<'a>) -> Result<(), Error> {
    let id = class.id.ok_or(Error::Damaged)?;
    if class.wrap == Some(2) {
        let wrapped = class.key.ok_or(Error::Damaged)?.try_into().map_err(|_| Error::Unsupported)?;
        if keys.insert(id, wrapped).is_some() { return Err(Error::Damaged); }
    }
    Ok(())
}

impl<'a> KeyBag<'a> {
    pub(super) fn parse(mut bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() > 64 * 1024 { return Err(Error::TooLarge); }
        let (mut salt, mut rounds, mut double_salt, mut double_rounds, mut kind) = (None, None, None, None, None);
        let mut seen_uuid = false;
        let mut current = None::<Class>;
        let mut keys = BTreeMap::new();
        while !bytes.is_empty() {
            let (header, remaining) = bytes.split_at_checked(8).ok_or(Error::Damaged)?;
            let len = integer(&header[4..])? as usize;
            let (item, next) = remaining.split_at_checked(len).ok_or(Error::Damaged)?;
            bytes = next;
            match &header[..4] {
                b"UUID" if item.len() != 16 => return Err(Error::Damaged),
                b"UUID" if !seen_uuid => seen_uuid = true,
                b"UUID" => {
                    if let Some(class) = current.replace(Class::default()) { class_key(&mut keys, class)?; }
                }
                tag => match current.as_mut() {
                    Some(class) => match tag {
                        b"CLAS" => once(&mut class.id, integer(item)?)?,
                        b"WRAP" => once(&mut class.wrap, integer(item)?)?,
                        b"WPKY" => once(&mut class.key, item)?,
                        _ => {}
                    },
                    None => match tag {
                        b"TYPE" => once(&mut kind, integer(item)?)?,
                        b"SALT" => once(&mut salt, item)?,
                        b"ITER" => once(&mut rounds, integer(item)?)?,
                        b"DPSL" => once(&mut double_salt, item)?,
                        b"DPIC" => once(&mut double_rounds, integer(item)?)?,
                        _ => {}
                    },
                }
            }
        }
        if let Some(class) = current { class_key(&mut keys, class)?; }
        if kind != Some(1) || keys.is_empty() || keys.len() > 32 { return Err(Error::Unsupported); }
        let salt = salt.filter(|salt| (8..=64).contains(&salt.len())).ok_or(Error::Unsupported)?;
        let double_salt = double_salt.filter(|salt| (8..=64).contains(&salt.len())).ok_or(Error::Unsupported)?;
        let rounds = rounds.filter(|count| *count <= 1_000_000).and_then(NonZeroU32::new).ok_or(Error::Unsupported)?;
        let double_rounds = double_rounds.filter(|count| *count <= 20_000_000).and_then(NonZeroU32::new).ok_or(Error::Unsupported)?;
        Ok(Self { salt, rounds, double_salt, double_rounds, keys })
    }

    pub(super) fn unlock(&self, password: &[u8]) -> Result<BTreeMap<u32, Secret>, Error> {
        let mut intermediate = QuietKey::default();
        let mut derived = QuietKey::default();
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, self.double_rounds, self.double_salt, password, &mut intermediate[..]);
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA1, self.rounds, self.salt, &intermediate[..], &mut derived[..]);
        let mut keys = BTreeMap::new();
        for (&class, wrapped) in &self.keys {
            if let Some(key) = crypto::unwrap(&derived, wrapped)? { keys.insert(class, key); }
        }
        if keys.is_empty() { return Err(Error::IncorrectPassword); }
        if keys.len() != self.keys.len() { return Err(Error::Damaged); }
        Ok(keys)
    }
}

type QuietKey = Zeroizing<[u8; 32]>;

pub(super) fn class_and_key(value: &Value) -> Result<(u32, &[u8; 40]), Error> {
    let wrapped = value.as_data().ok_or(Error::Damaged)?;
    if wrapped.len() != 44 { return Err(Error::Unsupported); }
    Ok((u32::from_le_bytes(wrapped[..4].try_into().map_err(|_| Error::Damaged)?),
        wrapped[4..].try_into().map_err(|_| Error::Damaged)?))
}

pub(super) struct Record { pub class: u32, pub key: [u8; 40], pub bytes: usize, pub digest: [u8; 20] }

pub(super) fn regular_record(blob: &[u8]) -> Option<Record> {
    let archive = archive(blob)?;
    let (objects, top) = decoded_root(&archive)?;
    let integer = |entry: &str| top.get(entry)?.as_unsigned_integer();
    // Flags in Files describe the record kind; also check the MBFile Unix mode itself.
    if integer("Mode")? & 0o170000 != 0o100000 { return None; }
    let class = u32::try_from(integer("ProtectionClass")?).ok()?;
    let key = item(objects, top, "EncryptionKey")?;
    let raw = key.as_dictionary().and_then(|dict| item(objects, dict, "NS.data")).unwrap_or(key);
    let (prefixed_class, key) = class_and_key(raw).ok()?;
    if prefixed_class != class { return None; }
    let digest = item(objects, top, "Digest")?;
    let digest = digest.as_dictionary().and_then(|dict| item(objects, dict, "NS.data")).unwrap_or(digest);
    Some(Record { class, key: *key, bytes: usize::try_from(integer("Size")?).ok()?, digest: digest.as_data()?.try_into().ok()? })
}

pub(in crate::backup) struct FileAttributes {
    pub mode: Option<u64>, pub bytes: Option<u64>, pub digest: Option<[u8; 20]>,
}

pub(in crate::backup) fn file_attributes(blob: &[u8]) -> Option<FileAttributes> {
    let archive = archive(blob)?;
    let (objects, top) = decoded_root(&archive)?;
    let raw = item(objects, top, "Digest");
    let digest = raw.and_then(|raw| {
        let value = raw.as_dictionary().and_then(|dict| item(objects, dict, "NS.data")).unwrap_or(raw);
        value.as_data()?.try_into().ok()
    });
    Some(FileAttributes { mode: top.get("Mode").and_then(Value::as_unsigned_integer),
        bytes: top.get("Size").and_then(Value::as_unsigned_integer), digest })
}

fn archive(blob: &[u8]) -> Option<Value> {
    if !(8..=128 * 1024).contains(&blob.len()) || !blob.starts_with(b"bplist00") { return None; }
    Value::from_reader(std::io::Cursor::new(blob)).ok()
}

fn decoded_root(archive: &Value) -> Option<(&[Value], &Dictionary)> {
    let dict = archive.as_dictionary()?;
    if dict.get("$archiver")?.as_string()? != "NSKeyedArchiver" { return None; }
    let objects = dict.get("$objects")?.as_array()?;
    if objects.len() > 1024 { return None; }
    let top = resolve(objects, dict.get("$top")?.as_dictionary()?.get("root")?)?.as_dictionary()?;
    Some((objects, top))
}

fn resolve<'a>(objects: &'a [Value], item: &'a Value) -> Option<&'a Value> {
    let index = usize::try_from(item.as_uid()?.get()).ok()?;
    objects.get(index)
}

fn item<'a>(objects: &'a [Value], map: &'a Dictionary, name: &str) -> Option<&'a Value> {
    let value = map.get(name)?;
    if value.as_uid().is_some() { resolve(objects, value) } else { Some(value) }
}

pub(super) fn with_manifest<T>(
    data: &mut [u8], validate: bool, read: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    if data.len() < 100 || !data.starts_with(b"SQLite format 3\0") { return Err(Error::Damaged); }
    if data[18..20] != [1, 1] { return Err(Error::Unsupported); }
    let page_size = u16::from_be_bytes(data[16..18].try_into().map_err(|_| Error::Damaged)?) as usize;
    let page_size = if page_size == 1 { 65_536 } else { page_size };
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() { return Err(Error::Damaged); }
    let pages = integer(&data[28..32])? as usize;
    let size = pages.checked_mul(page_size).filter(|n| *n > 0 && *n <= data.len()).ok_or(Error::Damaged)?;
    check_padding(&data[size..])?;
    let connection = Connection::open_in_memory().map_err(|_| Error::Unavailable)?;
    // Read-only and without FREEONCLOSE. The caller owns and wipes the buffer after SQLite closes.
    // No access to the borrowed buffer occurs while this connection exists.
    let rc = unsafe {
        ffi::sqlite3_deserialize(connection.handle(), c"main".as_ptr(), data.as_mut_ptr(),
            size as i64, size as i64, ffi::SQLITE_DESERIALIZE_READONLY)
    };
    if rc != ffi::SQLITE_OK { return Err(Error::Damaged); }
    connection.pragma_update(None, "trusted_schema", false).map_err(|_| Error::Damaged)?;
    connection.pragma_update(None, "query_only", true).map_err(|_| Error::Damaged)?;
    connection.pragma_update(None, "temp_store", "MEMORY").map_err(|_| Error::Damaged)?;
    if validate {
        let integrity: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0)).map_err(|_| Error::Damaged)?;
        if integrity != "ok" { return Err(Error::Damaged); }
        let exists = connection.query_row(
            "SELECT 1 FROM pragma_table_list('Files') WHERE schema='main' AND type='table'", [], |_| Ok(())
        );
        if exists.is_err() { return Err(Error::Unsupported); }
    }
    read(&connection)
}

pub(super) fn check_padding(trailing: &[u8]) -> Result<(), Error> {
    if trailing.len() <= 16 && (trailing.iter().all(|b| *b as usize == trailing.len())
        || (trailing.len() < 16 && trailing.iter().all(|b| *b == 0)))
    { Ok(()) } else { Err(Error::Damaged) }
}

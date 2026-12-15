// SPDX-License-Identifier: GPL-3.0-or-later

use std::{fs, io::{self, Read}, path::Path};
use rusqlite::Connection;
use serde::Serialize;
use tauri::{Manager, State, WebviewWindow, ipc::Response};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Desktop, photo_index::safe_segment, thumbnail};
use super::{content::{self, Error}, extract};

pub(super) const DOMAIN: &str = "CameraRollDomain";
pub(super) const DATABASE: &str = "Media/PhotoData/Photos.sqlite";
pub(super) const MAX_DB: u64 = 128 * 1024 * 1024;
const MAX_PREVIEW: u64 = 6 * 1024 * 1024;
const PAGE_SIZE: u64 = 50;
const ALBUMS: &str = "ZKIND=2 AND ZTRASHEDSTATE=0 AND Z_PK BETWEEN 1 AND 2147483647 AND length(trim(ZTITLE))>0";

#[derive(Serialize)]
pub(crate) struct Page<T> { entries: Vec<T>, total: u64, page: u64, page_size: u64 }

#[derive(Serialize)]
pub(crate) struct Album { id: u32, name: String }

#[derive(Serialize)]
pub(crate) struct Member {
    id: u32, name: String, folder: Option<String>, video: bool, preview: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct Relation { table: String, album: String, asset: String }

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum PreviewError { Source(Error), Image(thumbnail::ThumbnailError) }

impl From<Error> for PreviewError {
    fn from(value: Error) -> Self { Self::Source(value) }
}

pub(super) fn with_db<T>(desktop: &Desktop, token: Uuid, encrypted: bool,
    read: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    let read = |db: &Connection| {
        content::require_table(db, "ZGENERICALBUM")?;
        content::require_table(db, "ZASSET")?;
        read(db)
    };
    if encrypted {
        desktop.encrypted_backups.read_encrypted_sqlite(token, DOMAIN, DATABASE, MAX_DB, read)
    } else {
        let root = content::plain_root(desktop, token)?;
        let (db, _pin) = content::open_readonly_sqlite(&root, DOMAIN, DATABASE, MAX_DB)?;
        read(&db)
    }
}

#[tauri::command]
pub(crate) async fn backup_albums_page(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, page: u64,
) -> Result<Page<Album>, Error> {
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        with_db(&app.state::<Desktop>(), token, encrypted, |db| list(db, page))
    }).await.map_err(|_| Error::InvalidSelection)?
}

#[tauri::command]
pub(crate) async fn backup_album_members_page(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, album: u32, page: u64,
) -> Result<Page<Member>, Error> {
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        with_db(&app.state::<Desktop>(), token, encrypted, |db| members(db, album, page))
    }).await.map_err(|_| Error::InvalidSelection)?
}

#[tauri::command]
pub(crate) async fn preview_backup_album_member(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, album: u32, member: u32,
) -> Result<Response, PreviewError> {
    if member == 0 { return Err(Error::InvalidSelection.into()); }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let (name, folder, kind) = with_db(&desktop, token, encrypted, |db| {
            let sql = member_select(db, album, true)?;
            db.query_row(&sql, [album, member], |r| Ok((r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, u8>(3)?)))
                .map_err(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Error::Missing } else { e.into() })
        })?;
        if kind != 0 { return Err(Error::Unsupported.into()); }
        let path = preview_path(folder.as_deref(), &name).ok_or(Error::Unsupported)?;
        let bytes = if encrypted {
            let (id, record) = desktop.encrypted_backups.lookup_manifest_entry(token, DOMAIN, &path).map_err(Error::from)?;
            let (_, body) = desktop.encrypted_backups.preview_library(token, &id, record.as_deref().map(Vec::as_slice), MAX_PREVIEW)
                .map_err(Error::from)?;
            body.ok_or(Error::TooLarge)?
        } else {
            let root = content::plain_root(&desktop, token)?;
            let id = extract::manifest_id(&root, DOMAIN, &path).map_err(Error::from)?.ok_or(Error::Missing)?;
            let payload = extract::open_payload(&root, &id).map_err(Error::from)?;
            let size = payload.file.metadata().map_err(|_| Error::InvalidSelection)?.len();
            if size > MAX_PREVIEW { return Err(Error::TooLarge.into()); }
            let mut input = Zeroizing::new(Vec::with_capacity(size as usize));
            payload.file.take(MAX_PREVIEW + 1).read_to_end(&mut input).map_err(|_| Error::Damaged)?;
            if input.len() as u64 != size { return Err(Error::Damaged.into()); }
            input
        };
        thumbnail::decode_local_thumbnail(&name, &bytes).map(Response::new).map_err(PreviewError::Image)
    }).await.map_err(|_| Error::InvalidSelection)?
}

fn list(db: &Connection, page: u64) -> Result<Page<Album>, Error> {
    let total: i64 = db.query_row(&format!("SELECT count(*) FROM main.ZGENERICALBUM WHERE {ALBUMS}"), [], |r| r.get(0))?;
    let total = total as u64 + 1;
    let page = page.min((total - 1) / PAGE_SIZE);
    let default_page = page == 0;
    let mut entries = Vec::with_capacity(PAGE_SIZE as usize);
    if default_page { entries.push(Album { id: 0, name: String::new() }); }
    let sql = format!("SELECT Z_PK, substr(ZTITLE,1,160) FROM main.ZGENERICALBUM WHERE {ALBUMS}
        ORDER BY ZTITLE COLLATE NOCASE,Z_PK LIMIT ?1 OFFSET ?2");
    let mut stmt = db.prepare(&sql)?;
    let limit = PAGE_SIZE - u64::from(default_page);
    let offset = (page * PAGE_SIZE).saturating_sub(1);
    for row in stmt.query_map([limit as i64, offset as i64], |r| Ok(Album { id:r.get(0)?,name:r.get(1)? }))? {
        entries.push(row?);
    }
    Ok(Page { entries, total, page, page_size: PAGE_SIZE })
}

fn members(db: &Connection, album: u32, page: u64) -> Result<Page<Member>, Error> {
    let query = member_select(db, album, false)?;
    let total: i64 = db.query_row(&format!("SELECT count(*) FROM ({query})"), [album, 0], |r| r.get(0))?;
    let total = total as u64;
    let page = page.min(total.saturating_sub(1) / PAGE_SIZE);
    let mut stmt = db.prepare(&format!("{query} ORDER BY a.Z_PK LIMIT ?3 OFFSET ?4"))?;
    let entries = stmt.query_map([album as i64, 0, PAGE_SIZE as i64, (page * PAGE_SIZE) as i64], |row| {
        let (id, name, folder, kind): (u32, String, Option<String>, u8) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        let preview = kind == 0 && preview_path(folder.as_deref(), &name).is_some();
        Ok(Member { id, name, folder, video: kind == 1, preview })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Page { entries, total, page, page_size: PAGE_SIZE })
}

pub(super) fn member_select(db: &Connection, album: u32, single: bool) -> Result<String, Error> {
    let membership = if album == 0 {
        "?1=0".to_owned()
    } else {
        let r = relation(db)?;
        format!("EXISTS (SELECT 1 FROM main.{table} j JOIN main.ZGENERICALBUM g ON g.Z_PK=j.{album}
            WHERE j.{asset}=a.Z_PK AND g.Z_PK=?1 AND {album_filter})",
            table=r.table, album=r.album, asset=r.asset,
            album_filter="g.ZKIND=2 AND g.ZTRASHEDSTATE=0 AND length(trim(g.ZTITLE))>0")
    };
    let identity = if single { "a.Z_PK=?2" } else { "?2=0" };
    Ok(format!("SELECT a.Z_PK,a.ZFILENAME,CASE WHEN length(a.ZDIRECTORY)<=240 THEN a.ZDIRECTORY END,a.ZKIND
        FROM main.ZASSET a WHERE a.ZTRASHEDSTATE=0 AND a.ZHIDDEN=0 AND a.ZKIND IN (0,1)
        AND a.Z_PK BETWEEN 1 AND 2147483647 AND length(a.ZFILENAME) BETWEEN 1 AND 128
        AND {identity} AND {membership}"))
}

fn numbered(value: &str, suffix: &str) -> bool {
    value.strip_prefix("Z_").and_then(|name| name.strip_suffix(suffix))
        .is_some_and(|number| (1..=6).contains(&number.len()) && number.bytes().all(|c| c.is_ascii_digit()))
}

pub(super) fn relation(db: &Connection) -> Result<Relation, Error> {
    let mut tables = db.prepare("SELECT name FROM pragma_table_list WHERE schema='main' AND type='table' AND name GLOB 'Z_[0-9]*ASSETS' LIMIT 101")?;
    let mut relations = Vec::new();
    for table in tables.query_map([], |row| row.get::<_, String>(0))? {
        let table = table?;
        if !numbered(&table, "ASSETS") { continue; }
        let mut columns = db.prepare("SELECT name FROM pragma_table_info(?1)")?;
        let mut albums = Vec::new();
        let mut assets = Vec::new();
        for column in columns.query_map([&table], |row| row.get::<_, String>(0))? {
            let column = column?;
            if numbered(&column, "ALBUMS") { albums.push(column); }
            else if numbered(&column, "ASSETS") { assets.push(column); }
        }
        if let ([album], [asset]) = (albums.as_slice(), assets.as_slice()) {
            relations.push(Relation { table, album: album.clone(), asset: asset.clone() });
        }
    }
    if relations.len() != 1 { return Err(Error::Unsupported); }
    Ok(relations.remove(0))
}

fn preview_path(folder: Option<&str>, file: &str) -> Option<String> {
    let path = original_path(folder, file)?;
    let extension = file.rsplit_once('.')?.1.to_ascii_lowercase();
    matches!(extension.as_str(), "jpg" | "jpeg" | "png" | "heic" | "heif")
        .then_some(path)
}

pub(super) fn original_path(folder: Option<&str>, file: &str) -> Option<String> {
    let folder = folder?;
    let leaf = folder.strip_prefix("DCIM/")?;
    if !safe_segment(leaf) || leaf.starts_with('.') || !safe_segment(file) || file.starts_with('.') { return None; }
    Some(format!("Media/{folder}/{file}"))
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let root = data.join(super::external::AUDIT_DIRECTORY);
    for (folder, supported) in [("Synthetic-Albums", true), ("Synthetic-Albums-Unsupported", false)] {
        if root.join(folder).exists() { continue; }
        let snapshot = content::create_fixture(&root, folder, DOMAIN, DATABASE, |db| {
            if !supported { return db.execute_batch("CREATE TABLE Unsupported (id INTEGER)"); }
            db.execute_batch("CREATE TABLE ZGENERICALBUM(Z_PK INTEGER PRIMARY KEY,ZTITLE TEXT,ZKIND INTEGER,ZTRASHEDSTATE INTEGER);
                CREATE TABLE ZASSET(Z_PK INTEGER PRIMARY KEY,ZFILENAME TEXT,ZDIRECTORY TEXT,ZKIND INTEGER,ZTRASHEDSTATE INTEGER,ZHIDDEN INTEGER);
                CREATE TABLE Z_28ASSETS(Z_28ALBUMS INTEGER,Z_3ASSETS INTEGER);
                INSERT INTO ZGENERICALBUM VALUES (1,'Synthetic Weekend',2,0),(2,'Synthetic Empty',2,0),
                    (3,'Synthetic Shared Picks',2,0),(4,'Synthetic Folder',4000,0),(5,'Synthetic Deleted',2,1);
                INSERT INTO ZASSET VALUES (1,'Synthetic-Landscape.png','DCIM/100APPLE',0,0,0),
                    (2,'Synthetic-Missing.jpg','DCIM/101APPLE',0,0,0),(3,'Synthetic-Hidden.png','DCIM/100APPLE',0,0,1),
                    (4,'Synthetic-Video.mov','DCIM/101APPLE',1,0,0);
                INSERT INTO Z_28ASSETS VALUES (1,1),(1,2),(1,3),(1,4),(3,1),(4,1),(5,1);")
        })?;
        if !supported { continue; }
        let domain = Connection::open(snapshot.join("Manifest.db")).map_err(io::Error::other)?;
        let id = format!("{:040x}", 2);
        fs::write(snapshot.join("00").join(&id), include_bytes!("../../fixtures/synthetic-landscape.png"))?;
        domain.execute("INSERT INTO Files VALUES (?1, 1, ?2, ?3)", [id.as_str(), DOMAIN, "Media/DCIM/100APPLE/Synthetic-Landscape.png"])
            .map_err(io::Error::other)?;
        let video = format!("{:040x}", 3);
        fs::write(snapshot.join("00").join(&video), include_bytes!("../../fixtures/synthetic-live.mov"))?;
        domain.execute("INSERT INTO Files VALUES (?1, 1, ?2, ?3)", [video.as_str(), DOMAIN, "Media/DCIM/101APPLE/Synthetic-Video.mov"])
            .map_err(io::Error::other)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn albums_come_from_membership_not_camera_folders_and_reject_redirection() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE Z_26ASSETS(Z_26ALBUMS INTEGER,Z_3ASSETS INTEGER,Z_FOK_3ASSETS INTEGER);").unwrap();
        let mapping = relation(&db).unwrap();
        assert_eq!(mapping, Relation { table: "Z_26ASSETS".into(), album: "Z_26ALBUMS".into(), asset: "Z_3ASSETS".into() });
        db.execute_batch("CREATE TABLE Z_28ASSETS(Z_28ALBUMS INTEGER,Z_3ASSETS INTEGER);").unwrap();
        assert_eq!(relation(&db), Err(Error::Unsupported));
        assert_eq!(preview_path(Some("DCIM/100APPLE"), "example.jpg").as_deref(), Some("Media/DCIM/100APPLE/example.jpg"));
        assert_eq!(preview_path(Some("DCIM/../private"), "example.jpg"), None);
        assert_eq!(preview_path(Some("DCIM/100APPLE"), "../text.jpg"), None);
    }

    #[test]
    fn encrypted_album_queries_paginate_and_filter_hidden_or_trashed() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE ZGENERICALBUM(Z_PK INTEGER PRIMARY KEY,ZTITLE TEXT,ZKIND INTEGER,ZTRASHEDSTATE INTEGER);
            CREATE TABLE ZASSET(Z_PK INTEGER PRIMARY KEY,ZFILENAME TEXT,ZDIRECTORY TEXT,ZKIND INTEGER,ZTRASHEDSTATE INTEGER,ZHIDDEN INTEGER);
            CREATE TABLE Z_28ASSETS(Z_28ALBUMS INTEGER,Z_3ASSETS INTEGER);
            INSERT INTO ZGENERICALBUM VALUES (1,'Encrypted Album',2,0);").unwrap();
        for idx in 1..=65 {
            db.execute(
                "INSERT INTO ZASSET VALUES (?1, ?2, 'DCIM/100APPLE', 0, 0, 0)",
                rusqlite::params![idx, format!("IMG_{idx:04}.png")],
            ).unwrap();
            db.execute("INSERT INTO Z_28ASSETS VALUES (1, ?1)", [idx]).unwrap();
        }
        // Hidden & trashed must not appear
        db.execute_batch("INSERT INTO ZASSET VALUES (100,'Hidden.png','DCIM/100APPLE',0,0,1),(101,'Trashed.png','DCIM/100APPLE',0,1,0);
            INSERT INTO Z_28ASSETS VALUES (1,100),(1,101);").unwrap();
        let catalog = list(&db, 0).unwrap();
        assert_eq!(catalog.total, 2);
        assert_eq!(catalog.entries[0].id, 0);
        assert_eq!(members(&db, 1, 0).unwrap().total, 65);
        assert_eq!(members(&db, 1, 1).unwrap().entries.len(), 15);
        db.execute("INSERT INTO Z_28ASSETS VALUES (1,1)", []).unwrap();
        assert_eq!(members(&db, 1, 0).unwrap().total, 65);
        assert_eq!(members(&db, 0, 0).unwrap().total, 65);
        for id in 2..=105 {
            db.execute("INSERT INTO ZGENERICALBUM VALUES (?1, ?2, 2, 0)",
                rusqlite::params![id, format!("Gallery {id:03}")]).unwrap();
        }
        let tail = list(&db, 2).unwrap();
        assert_eq!((tail.total,tail.entries.len()), (106,6));
        assert_eq!(tail.entries.last().unwrap().id,105);
    }
}

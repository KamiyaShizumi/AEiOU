// SPDX-License-Identifier: GPL-3.0-or-later

use std::{io, path::Path};
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::Desktop;
use super::content::{self, Error};

const DOMAIN: &str = "AppDomainGroup-group.com.apple.notes";
const DATABASE: &str = "NoteStore.sqlite";
const MAX_NOTES: usize = 200;

#[derive(Serialize)]
pub(crate) struct Listing { entries: Vec<Note>, limited: bool }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    title: Option<String>,
    folder: Option<String>,
    snippet: Option<String>,
    modified_unix_ms: Option<i64>,
    protected: bool,
}

#[tauri::command]
pub(crate) async fn read_backup_notes(desktop: State<'_, Desktop>, token: Uuid) -> Result<Listing, Error> {
    content::with_selected(&desktop, token, |root| {
        let (db, _pin) = content::database(root, DOMAIN, DATABASE, 128 * 1024 * 1024)?;
        notes(&db)
    }).await
}

fn notes(db: &Connection) -> Result<Listing, Error> {
    content::require_table(db, "ZICCLOUDSYNCINGOBJECT")?;
    let mut query = db.prepare(
        "SELECT
          CASE WHEN obj.ZISPASSWORDPROTECTED=0 THEN substr(obj.ZTITLE1,1,160) END,
          CASE WHEN obj.ZISPASSWORDPROTECTED=0 THEN substr(folder.ZTITLE2,1,120) END,
          CASE WHEN obj.ZISPASSWORDPROTECTED=0 THEN substr(obj.ZSNIPPET,1,500) END,
          obj.ZMODIFICATIONDATE, obj.ZISPASSWORDPROTECTED IS NOT 0
         FROM ZICCLOUDSYNCINGOBJECT obj
         LEFT JOIN ZICCLOUDSYNCINGOBJECT folder ON folder.Z_PK=obj.ZFOLDER
         WHERE obj.ZNOTEDATA IS NOT NULL AND coalesce(obj.ZMARKEDFORDELETION,0)=0
           AND coalesce(folder.ZTITLE2,'') NOT IN ('Recently Deleted','最近删除')
         ORDER BY obj.ZMODIFICATIONDATE DESC, obj.Z_PK DESC LIMIT ?1",
    )?;
    let mut entries = query.query_map([(MAX_NOTES + 1) as u32], |row| {
        let seconds = row.get::<_, Option<f64>>(3).ok().flatten();
        let modified_unix_ms = seconds.filter(|seconds| (0.0..=3_000_000_000.0).contains(seconds))
            .map(|seconds| ((seconds + 978_307_200.0) * 1000.0) as i64);
        Ok(Note {
            title: row.get(0)?, folder: row.get(1)?, snippet: row.get(2)?,
            modified_unix_ms, protected: row.get(4)?,
        })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let limited = entries.len() > MAX_NOTES;
    entries.truncate(MAX_NOTES);
    Ok(Listing { entries, limited })
}

const SCHEMA: &str = "CREATE TABLE ZICCLOUDSYNCINGOBJECT (
    Z_PK INTEGER PRIMARY KEY, ZTITLE1 TEXT, ZTITLE2 TEXT, ZSNIPPET TEXT, ZMODIFICATIONDATE REAL,
    ZISPASSWORDPROTECTED INTEGER, ZFOLDER INTEGER, ZNOTEDATA INTEGER, ZMARKEDFORDELETION INTEGER);";
const ROWS: &str = "INSERT INTO ZICCLOUDSYNCINGOBJECT VALUES
    (1,NULL,'Synthetic Notebook',NULL,700000000,0,NULL,NULL,0),
    (2,'Synthetic Field Notes',NULL,'Bring the synthetic atlas.',725900500,0,1,2,0),
    (3,'Synthetic Checklist',NULL,'Check the synthetic archive index.',725900600,0,1,3,0),
    (4,'Synthetic Protected Title',NULL,'Synthetic Protected Text',725900800,1,1,4,0),
    (5,'Synthetic Deleted Note',NULL,'Deleted text',725900900,0,1,5,1);";

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let root = data.join(super::external::AUDIT_DIRECTORY);
    for (name, fill) in [("Synthetic-Notes", true), ("Synthetic-Notes-Empty", false)] {
        content::create_fixture(&root, name, DOMAIN, DATABASE, |db| {
            db.execute_batch(SCHEMA)?;
            if fill { db.execute_batch(ROWS)?; }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_and_deleted_note_content_never_enters_the_response() {
        let database = Connection::open_in_memory().unwrap();
        database.execute_batch(SCHEMA).unwrap();
        database.execute_batch(ROWS).unwrap();
        let listing = notes(&database).unwrap();
        assert_eq!(listing.entries.len(), 3);
        assert!(listing.entries[0].protected);
        assert!(listing.entries[0].title.is_none() && listing.entries[0].snippet.is_none());
        let response = serde_json::to_string(&listing).unwrap();
        assert!(!response.contains("Synthetic Protected"));
        assert!(!response.contains("Synthetic Deleted"));
        assert!(response.contains("Synthetic Field Notes"));
    }
}

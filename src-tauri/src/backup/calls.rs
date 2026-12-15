// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use rusqlite::{Connection, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{batch, content::{self, Error as ContentError}, extract::{self, ExtractError}};
use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::windows_component};

const DOMAIN: &str = "HomeDomain";
const DATABASE: &str = "Library/CallHistoryDB/CallHistory.storedata";
const LEGACY_DOMAIN: &str = "WirelessDomain";
const LEGACY_DATABASE: &str = "Library/CallHistory/call_history.db";
const MAX_DB: u64 = 64 * 1024 * 1024;
const PAGE_SIZE: u64 = 50;
const MAX_EXPORT_ROWS: usize = 5_000;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CallsError {
    Busy,
    InvalidSelection,
    Encrypted,
    Missing,
    Damaged,
    Unsupported,
    TooLarge,
    Exists,
    Destination,
    Unavailable,
}

impl From<ContentError> for CallsError {
    fn from(error: ContentError) -> Self {
        match error {
            ContentError::Busy => Self::Busy,
            ContentError::Encrypted => Self::Encrypted,
            ContentError::Missing => Self::Missing,
            ContentError::Damaged => Self::Damaged,
            ContentError::Unsupported => Self::Unsupported,
            ContentError::TooLarge => Self::TooLarge,
            ContentError::InvalidDestination => Self::Destination,
            ContentError::InvalidSelection => Self::InvalidSelection,
        }
    }
}

fn map_sqlite_error(error: rusqlite::Error) -> ContentError {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase) => ContentError::Damaged,
        _ => ContentError::Unsupported,
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CallRow {
    id: i64,
    address: String,
    name: String,
    direction: &'static str,
    answered: bool,
    duration_seconds: u64,
    service: String,
    time_unix_ms: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CallPage {
    entries: Vec<CallRow>,
    total: u64,
    total_all: u64,
    page: u64,
    page_size: u64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CallsExportFormat {
    Csv,
    Txt,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CallsExportReceipt {
    name: String,
    count: usize,
    sha256: String,
}

#[tauri::command]
pub(crate) async fn backup_calls_page(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    token: Uuid,
    encrypted: bool,
    query: String,
    page: u64,
) -> Result<CallPage, CallsError> {
    let clean_query = query.trim().to_owned();
    if clean_query.chars().count() > 160 || clean_query.chars().any(char::is_control) {
        return Err(CallsError::InvalidSelection);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| CallsError::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        with_calls_db(&desktop, token, encrypted, |db| query_calls_page(db, &clean_query, page))
    }).await.map_err(|_| CallsError::InvalidSelection)?
}

#[tauri::command]
pub(crate) async fn export_backup_calls(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    token: Uuid,
    encrypted: bool,
    ids: Vec<i64>,
    format: CallsExportFormat,
    simplified_chinese: bool,
) -> Result<Option<CallsExportReceipt>, CallsError> {
    if ids.is_empty() || ids.len() > MAX_EXPORT_ROWS || ids.iter().any(|&id| id <= 0) {
        return Err(CallsError::InvalidSelection);
    }
    let unique: HashSet<i64> = ids.iter().copied().collect();
    if unique.len() != ids.len() {
        return Err(CallsError::InvalidSelection);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| CallsError::Busy)?;
    let app_read = window.app_handle().clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let desktop = app_read.state::<Desktop>();
        with_calls_db(&desktop, token, encrypted, |db| query_calls_by_ids(db, &ids))
    }).await.map_err(|_| CallsError::InvalidSelection)??;
    if selected.len() != unique.len() {
        return Err(CallsError::InvalidSelection);
    }
    let payload = Zeroizing::new(match format {
        CallsExportFormat::Csv => format_csv(&selected),
        CallsExportFormat::Txt => format_txt(&selected),
    });
    let suggested = match format {
        CallsExportFormat::Csv => "AEiOU-Calls.csv",
        CallsExportFormat::Txt => "AEiOU-Calls.txt",
    };

    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit {
        ensure_directory(root).map_err(|_| CallsError::Destination)?;
    }
    let start = audit.clone();
    let Some(target) = local_tools::pick(window.clone(), move |owner| {
        folder_picker::save_file(owner, start.as_deref(), simplified_chinese, suggested)
    }).await.map_err(|_| CallsError::Unavailable)? else {
        return Ok(None);
    };

    let app_write = window.app_handle().clone();
    let selected_count = selected.len();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app_write.state::<Desktop>();
        let backup_root = if encrypted {
            desktop.encrypted_backups.batch_root(token).map_err(|_| CallsError::InvalidSelection)?
        } else {
            content::plain_root(&desktop, token).map_err(CallsError::from)?
        };
        let parent = target.parent().ok_or(CallsError::Destination)?;
        let name = target.file_name().and_then(|n| n.to_str()).filter(|n| windows_component(n))
            .ok_or(CallsError::Destination)?;
        let directory = batch::approved_destination(&backup_root, parent, audit.as_deref())
            .map_err(|_| CallsError::Destination)?;
        let extracted = extract::write_verified(
            &directory,
            name,
            &|| false,
            |out| extract::transfer(payload.as_slice(), out, &|| false),
            |stage, final_path| {
                content::verify_session_active(&desktop, token, encrypted)?;
                extract::publish(stage, final_path)
            },
        ).map_err(|err| match err {
            ExtractError::Exists => CallsError::Exists,
            ExtractError::InvalidDestination => CallsError::Destination,
            _ => CallsError::Unavailable,
        })?;
        let sha256 = serde_json::to_value(&extracted).ok()
            .and_then(|v| v.get("sha256").and_then(|s| s.as_str()).map(str::to_owned))
            .unwrap_or_default();
        Ok(Some(CallsExportReceipt { name: name.to_owned(), count: selected_count, sha256 }))
    }).await.map_err(|_| CallsError::Unavailable)?
}

fn with_calls_db<T>(
    desktop: &Desktop,
    token: Uuid,
    encrypted: bool,
    action: impl FnOnce(&Connection) -> Result<T, ContentError>,
) -> Result<T, CallsError> {
    if encrypted {
        match desktop.encrypted_backups.read_encrypted_sqlite(token, DOMAIN, DATABASE, MAX_DB, action) {
            Ok(val) => Ok(val),
            Err(ContentError::Missing) => {
                if desktop.encrypted_backups.has_manifest_entry(token, LEGACY_DOMAIN, LEGACY_DATABASE)
                    .unwrap_or(false)
                {
                    Err(CallsError::Unsupported)
                } else {
                    Err(CallsError::Missing)
                }
            }
            Err(err) => Err(CallsError::from(err)),
        }
    } else {
        let root = content::plain_root(desktop, token).map_err(CallsError::from)?;
        match content::open_readonly_sqlite(&root, DOMAIN, DATABASE, MAX_DB) {
            Ok((db, _pin)) => action(&db).map_err(CallsError::from),
            Err(ContentError::Missing) => {
                if extract::manifest_id(&root, LEGACY_DOMAIN, LEGACY_DATABASE).ok().flatten().is_some() {
                    Err(CallsError::Unsupported)
                } else {
                    Err(CallsError::Missing)
                }
            }
            Err(err) => Err(CallsError::from(err)),
        }
    }
}

struct CallSchema {
    has_name: bool,
    has_service: bool,
    has_calltype: bool,
}

fn inspect_schema(db: &Connection) -> Result<CallSchema, ContentError> {
    if !content::has_table(db, "ZCALLRECORD")? {
        return Err(ContentError::Unsupported);
    }
    let cols = content::table_columns(db, "ZCALLRECORD")?;
    for required in ["Z_PK", "ZDATE", "ZDURATION", "ZORIGINATED", "ZANSWERED", "ZADDRESS"] {
        if !cols.contains(required) {
            return Err(ContentError::Unsupported);
        }
    }
    Ok(CallSchema {
        has_name: cols.contains("ZNAME"),
        has_service: cols.contains("ZSERVICE_PROVIDER"),
        has_calltype: cols.contains("ZCALLTYPE"),
    })
}

fn build_select_sql(schema: &CallSchema) -> (String, String) {
    let name_expr = if schema.has_name { "ZNAME" } else { "NULL" };
    let service_expr = if schema.has_service { "ZSERVICE_PROVIDER" } else { "NULL" };
    let calltype_expr = if schema.has_calltype { "ZCALLTYPE" } else { "NULL" };
    let mut search_parts = vec!["instr(lower(CAST(coalesce(ZADDRESS, '') AS TEXT)), lower(?1)) > 0"];
    if schema.has_name { search_parts.push("instr(lower(coalesce(ZNAME, '')), lower(?1)) > 0"); }
    if schema.has_service { search_parts.push("instr(lower(coalesce(ZSERVICE_PROVIDER, '')), lower(?1)) > 0"); }
    let search_clause = format!("(?1 = '' OR ({}))", search_parts.join(" OR "));
    let select_cols = format!(
        "Z_PK, ZADDRESS, {name_expr}, ZORIGINATED, ZANSWERED, ZDURATION, {service_expr}, {calltype_expr}, ZDATE"
    );
    (select_cols, search_clause)
}

fn read_text_or_blob(row: &rusqlite::Row<'_>, idx: usize, max_chars: usize) -> String {
    let raw = match row.get_ref(idx) {
        Ok(ValueRef::Text(bytes)) => std::str::from_utf8(bytes).ok().map(str::to_owned),
        Ok(ValueRef::Blob(bytes)) => std::str::from_utf8(bytes).ok().map(str::to_owned),
        _ => None,
    };
    content::clean_inline_text(raw, max_chars)
}

fn read_apple_date_ms(row: &rusqlite::Row<'_>, idx: usize) -> Option<i64> {
    let secs = match row.get_ref(idx).ok()? {
        ValueRef::Real(v) if v.is_finite() => v.trunc() as i64,
        ValueRef::Integer(v) => v,
        _ => return None,
    };
    if !(1..=3_000_000_000).contains(&secs) {
        return None;
    }
    Some((secs + 978_307_200) * 1000)
}

fn read_duration_seconds(row: &rusqlite::Row<'_>, idx: usize) -> u64 {
    let secs = match row.get_ref(idx) {
        Ok(ValueRef::Real(v)) if v.is_finite() && v >= 0.0 => v.round() as u64,
        Ok(ValueRef::Integer(v)) if v >= 0 => v as u64,
        _ => 0,
    };
    secs.min(86_400 * 30)
}

fn normalize_service(raw: &str, calltype: Option<i64>) -> String {
    match raw {
        "com.apple.Telephony" => "Phone".to_owned(),
        "com.apple.FaceTime" => match calltype {
            Some(8) => "FaceTime Video".to_owned(),
            Some(16) => "FaceTime Audio".to_owned(),
            _ => "FaceTime".to_owned(),
        },
        "" => match calltype {
            Some(8) => "FaceTime Video".to_owned(),
            Some(16) => "FaceTime Audio".to_owned(),
            _ => "Phone".to_owned(),
        },
        other => other.to_owned(),
    }
}

fn map_call_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CallRow> {
    let id: i64 = row.get(0)?;
    let address = read_text_or_blob(row, 1, 160);
    let name = read_text_or_blob(row, 2, 160);
    let originated = row.get::<_, Option<i64>>(3).ok().flatten().unwrap_or(0) != 0;
    let answered = row.get::<_, Option<i64>>(4).ok().flatten().unwrap_or(0) != 0;
    let direction = if originated {
        "outgoing"
    } else if answered {
        "incoming"
    } else {
        "missed"
    };
    let duration_seconds = read_duration_seconds(row, 5);
    let raw_service = read_text_or_blob(row, 6, 64);
    let calltype = row.get::<_, Option<i64>>(7).ok().flatten();
    let service = normalize_service(&raw_service, calltype);
    let time_unix_ms = read_apple_date_ms(row, 8);
    Ok(CallRow {
        id,
        address,
        name,
        direction,
        answered,
        duration_seconds,
        service,
        time_unix_ms,
    })
}

fn query_calls_page(db: &Connection, query: &str, page: u64) -> Result<CallPage, ContentError> {
    let schema = inspect_schema(db)?;
    let (select_cols, search_clause) = build_select_sql(&schema);

    let total_all: u64 = db.query_row("SELECT count(*) FROM ZCALLRECORD WHERE Z_PK > 0", [], |r| r.get::<_, i64>(0))
        .map_err(map_sqlite_error)?
        .max(0) as u64;

    let count_sql = format!("SELECT count(*) FROM ZCALLRECORD WHERE Z_PK > 0 AND {search_clause}");
    let total: u64 = db.query_row(&count_sql, [query], |r| r.get::<_, i64>(0))
        .map_err(map_sqlite_error)?
        .max(0) as u64;

    let offset = page.saturating_mul(PAGE_SIZE);
    let page_sql = format!(
        "SELECT {select_cols} FROM ZCALLRECORD WHERE Z_PK > 0 AND {search_clause}
         ORDER BY ZDATE DESC, Z_PK DESC LIMIT ?2 OFFSET ?3"
    );
    let mut stmt = db.prepare(&page_sql).map_err(map_sqlite_error)?;
    let entries = stmt
        .query_map(params![query, PAGE_SIZE as i64, offset as i64], map_call_row)
        .map_err(map_sqlite_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(map_sqlite_error)?;

    Ok(CallPage {
        entries,
        total,
        total_all,
        page,
        page_size: PAGE_SIZE,
    })
}

fn query_calls_by_ids(db: &Connection, ids: &[i64]) -> Result<Vec<CallRow>, ContentError> {
    let schema = inspect_schema(db)?;
    let (select_cols, _) = build_select_sql(&schema);
    let placeholders = std::iter::repeat("?").take(ids.len()).collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT {select_cols} FROM ZCALLRECORD WHERE Z_PK IN ({placeholders})
         ORDER BY ZDATE DESC, Z_PK DESC"
    );
    let mut stmt = db.prepare(&sql).map_err(map_sqlite_error)?;
    let entries = stmt
        .query_map(rusqlite::params_from_iter(ids.iter()), map_call_row)
        .map_err(map_sqlite_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(map_sqlite_error)?;
    Ok(entries)
}

fn format_csv(entries: &[CallRow]) -> Vec<u8> {
    let mut out = String::from("Id,TimeUTC,Direction,Answered,DurationSeconds,Service,Address,Name\r\n");
    for item in entries {
        let time = item.time_unix_ms.map(content::format_utc_iso).unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\r\n",
            item.id,
            content::csv_cell(&time),
            item.direction,
            if item.answered { "true" } else { "false" },
            item.duration_seconds,
            content::csv_cell(&item.service),
            content::csv_cell(&item.address),
            content::csv_cell(&item.name),
        ));
    }
    out.into_bytes()
}

fn format_txt(entries: &[CallRow]) -> Vec<u8> {
    let mut out = String::from("# AEiOU Backup Call History Export\r\n\r\n");
    for item in entries {
        let time = item.time_unix_ms.map(content::format_utc_iso).unwrap_or_else(|| "Unknown".to_owned());
        let who = match (item.name.is_empty(), item.address.is_empty()) {
            (false, false) => format!("{} ({})", item.name, item.address),
            (false, true) => item.name.clone(),
            (true, false) => item.address.clone(),
            (true, true) => "-".to_owned(),
        };
        out.push_str(&format!(
            "[{time}] {} | {} | {}s | {who}\r\n",
            item.direction, item.service, item.duration_seconds
        ));
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blob_and_text_addresses_paginates_searches_and_formats_csv_safely() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE ZCALLRECORD(
                Z_PK INTEGER PRIMARY KEY,
                ZDATE REAL,
                ZDURATION REAL,
                ZORIGINATED INTEGER,
                ZANSWERED INTEGER,
                ZADDRESS BLOB,
                ZNAME TEXT,
                ZSERVICE_PROVIDER TEXT,
                ZCALLTYPE INTEGER
            );"
        ).unwrap();
        for i in 1..=65i64 {
            let (addr_blob, name, orig, ans, svc, ctype) = match i {
                1 => (b"=FormulaCaller".to_vec(), "Formula One".to_owned(), 1, 1, "com.apple.Telephony", 1),
                2 => (b"+86-13900139000".to_vec(), "  +Padded".to_owned(), 0, 1, "com.apple.FaceTime", 16),
                10 => (b"555-NEEDLE".to_vec(), "PageTwo Caller".to_owned(), 0, 0, "com.apple.FaceTime", 8),
                _ => (format!("10000{i}").into_bytes(), format!("Caller {i}"), i % 2, 1, "com.apple.Telephony", 1),
            };
            if i % 2 == 0 {
                db.execute(
                    "INSERT INTO ZCALLRECORD VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![i, 725_900_000.0 + i as f64, (i * 5) as f64, orig, ans, addr_blob, name, svc, ctype],
                ).unwrap();
            } else {
                let addr_text = String::from_utf8(addr_blob).unwrap();
                db.execute(
                    "INSERT INTO ZCALLRECORD VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![i, 725_900_000.0 + i as f64, (i * 5) as f64, orig, ans, addr_text, name, svc, ctype],
                ).unwrap();
            }
        }

        let p0 = query_calls_page(&db, "", 0).unwrap();
        assert_eq!(p0.total, 65);
        assert_eq!(p0.entries.len(), 50);
        assert_eq!(p0.entries[0].id, 65);
        assert_eq!(p0.entries[0].service, "Phone");

        let p1 = query_calls_page(&db, "", 1).unwrap();
        assert_eq!(p1.entries.len(), 15);
        assert_eq!(p1.entries[14].id, 1);

        let searched = query_calls_page(&db, "555-NEEDLE", 0).unwrap();
        assert_eq!(searched.total, 1);
        assert_eq!(searched.entries[0].direction, "missed");
        assert_eq!(searched.entries[0].service, "FaceTime Audio".replace("Audio", "Video"));

        let selected = query_calls_by_ids(&db, &[1, 2, 10]).unwrap();
        assert_eq!(selected.len(), 3);
        let csv = String::from_utf8(format_csv(&selected)).unwrap();
        assert!(csv.contains("'=FormulaCaller"));
        assert!(csv.contains("'+86-13900139000"));
        assert!(csv.contains("'+Padded"));
        assert_eq!(content::csv_cell("  +raw"), "'  +raw");
        let txt = String::from_utf8(format_txt(&selected)).unwrap();
        assert!(txt.contains("FaceTime Audio"));
        assert!(txt.contains("FaceTime Video"));

        let bad_db = Connection::open_in_memory().unwrap();
        bad_db.execute_batch("CREATE TABLE ZCALLRECORD(Z_PK INTEGER PRIMARY KEY);").unwrap();
        assert_eq!(query_calls_page(&bad_db, "", 0).err(), Some(ContentError::Unsupported));
    }
}

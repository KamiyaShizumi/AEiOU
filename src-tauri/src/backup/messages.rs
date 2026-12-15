// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Read},
    path::Path,
    sync::atomic::Ordering,
};

use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WebviewWindow, ipc::Response};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{
    batch,
    content::{self, Error as ContentError},
    encrypted,
    extract::{self, ExtractError},
};
use crate::{
    Desktop, ensure_directory, folder_picker, local_tools,
    media_destination::{Destination, windows_component},
    thumbnail,
};

const DOMAIN: &str = "HomeDomain";
const DATABASE: &str = "Library/SMS/sms.db";
const ATTACHMENT_DOMAINS: [&str; 2] = ["MediaDomain", "HomeDomain"];
const MAX_DB: u64 = 128 * 1024 * 1024;
const MAX_MESSAGES: usize = 300;
const PAGE_SIZE: u64 = 50;
const MAX_EXPORT_ROWS: usize = 5_000;
const MAX_EXPORT_TEXT_CHARS: usize = 16_384;
const MAX_ATTACHMENTS_PER_MESSAGE: usize = 32;
const MAX_ATTACHMENT_PREVIEW_BYTES: u64 = 6 * 1024 * 1024;
const MAX_ATTACHMENT_EXPORT_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ATTACHMENT_EXPORT_BATCH: usize = 200;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MessagesError {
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

impl From<ContentError> for MessagesError {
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

#[derive(Serialize)]
pub(crate) struct Listing { entries: Vec<Message>, limited: bool }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    text: String,
    outgoing: bool,
    service: Option<&'static str>,
    time_unix_ms: Option<i64>,
    truncated: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AttachmentStatus {
    Available,
    Missing,
    Corrupt,
    TooLarge,
    Unsupported,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessageAttachment {
    id: i64,
    name: String,
    mime_type: String,
    size_bytes: Option<u64>,
    status: AttachmentStatus,
    previewable: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessageRow {
    id: i64,
    text: String,
    contact: String,
    outgoing: bool,
    service: Option<&'static str>,
    time_unix_ms: Option<i64>,
    truncated: bool,
    attachment_count: u32,
    attachment_only: bool,
    attachments: Vec<MessageAttachment>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessagePage {
    entries: Vec<MessageRow>,
    total: u64,
    total_all: u64,
    page: u64,
    page_size: u64,
    has_attachment_metadata: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MessagesExportFormat {
    Csv,
    Txt,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessagesExportReceipt {
    name: String,
    count: usize,
    sha256: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttachmentPick {
    message_id: i64,
    attachment_id: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AttachmentExportOutcome {
    Saved,
    Exists,
    Missing,
    Corrupt,
    TooLarge,
    Unsupported,
    Cancelled,
    Failed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttachmentExportRow {
    message_id: i64,
    attachment_id: i64,
    name: String,
    status: AttachmentExportOutcome,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttachmentExportResult {
    cancelled: bool,
    items: Vec<AttachmentExportRow>,
}

#[derive(Clone)]
struct RawAttachment {
    message_id: i64,
    attachment_id: i64,
    filename: Option<String>,
    transfer_name: Option<String>,
    mime_type: String,
    total_bytes: Option<u64>,
}

#[tauri::command]
pub(crate) async fn read_backup_messages(desktop: State<'_, Desktop>, token: Uuid) -> Result<Listing, ContentError> {
    content::with_selected(&desktop, token, |root| {
        let (db, _pin) = content::database(root, DOMAIN, DATABASE, MAX_DB)?;
        messages(&db)
    }).await
}

#[tauri::command]
pub(crate) async fn backup_messages_page(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    token: Uuid,
    encrypted: bool,
    query: String,
    page: u64,
) -> Result<MessagePage, MessagesError> {
    let clean_query = query.trim().to_owned();
    if clean_query.chars().count() > 160 || clean_query.chars().any(char::is_control) {
        return Err(MessagesError::InvalidSelection);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| MessagesError::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let (mut page_data, raw_attachments) = with_messages_db(&desktop, token, encrypted, |db| {
            let page_data = query_messages_page(db, &clean_query, page)?;
            let ids: Vec<i64> = page_data.entries.iter().map(|e| e.id).collect();
            let raw_atts = query_page_attachments(db, &ids)?;
            Ok((page_data, raw_atts))
        })?;
        if !raw_attachments.is_empty() {
            let mut by_msg: BTreeMap<i64, Vec<MessageAttachment>> = BTreeMap::new();
            for raw in raw_attachments {
                let resolved = resolve_attachment_for_listing(&desktop, token, encrypted, &raw);
                let bucket = by_msg.entry(raw.message_id).or_default();
                if bucket.len() < MAX_ATTACHMENTS_PER_MESSAGE {
                    bucket.push(resolved);
                }
            }
            for row in &mut page_data.entries {
                if let Some(atts) = by_msg.remove(&row.id) {
                    row.attachments = atts;
                }
            }
        }
        Ok(page_data)
    }).await.map_err(|_| MessagesError::InvalidSelection)?
}

#[tauri::command]
pub(crate) async fn preview_backup_message_attachment(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    token: Uuid,
    encrypted: bool,
    message_id: i64,
    attachment_id: i64,
) -> Result<Response, MessagesError> {
    if message_id <= 0 || attachment_id <= 0 {
        return Err(MessagesError::InvalidSelection);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| MessagesError::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let raw = with_messages_db(&desktop, token, encrypted, |db| {
            query_single_attachment(db, message_id, attachment_id)
        })?;
        let (logical, name) = resolve_attachment_path(raw.filename.as_deref(), raw.transfer_name.as_deref())
            .ok_or(MessagesError::Unsupported)?;
        if !is_previewable_image(&name, &raw.mime_type) {
            return Err(MessagesError::Unsupported);
        }
        let bytes = read_attachment_preview_bytes(&desktop, token, encrypted, &logical)?;
        thumbnail::decode_local_thumbnail(&name, &bytes)
            .map(Response::new)
            .map_err(|err| match err {
                thumbnail::ThumbnailError::TooLarge => MessagesError::TooLarge,
                thumbnail::ThumbnailError::Unsupported | thumbnail::ThumbnailError::DecoderUnavailable => MessagesError::Unsupported,
                _ => MessagesError::Damaged,
            })
    }).await.map_err(|_| MessagesError::InvalidSelection)?
}

#[tauri::command]
pub(crate) async fn export_backup_message_attachments(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    token: Uuid,
    encrypted: bool,
    items: Vec<AttachmentPick>,
    operation: Uuid,
    simplified_chinese: bool,
) -> Result<Option<AttachmentExportResult>, MessagesError> {
    if items.is_empty() || items.len() > MAX_ATTACHMENT_EXPORT_BATCH {
        return Err(MessagesError::InvalidSelection);
    }
    let mut seen = HashSet::with_capacity(items.len());
    for pick in &items {
        if pick.message_id <= 0 || pick.attachment_id <= 0 || !seen.insert((pick.message_id, pick.attachment_id)) {
            return Err(MessagesError::InvalidSelection);
        }
    }

    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| MessagesError::Busy)?;
    let (stop, _running) = desktop.backup_batches.begin(operation).map_err(|_| MessagesError::Busy)?;
    let app_preflight = window.app_handle().clone();
    let picks_preflight = items.clone();
    let raws = tauri::async_runtime::spawn_blocking(move || {
        let desktop = app_preflight.state::<Desktop>();
        with_messages_db(&desktop, token, encrypted, |db| {
            let mut out = Vec::with_capacity(picks_preflight.len());
            for pick in &picks_preflight {
                out.push(query_single_attachment(db, pick.message_id, pick.attachment_id)?);
            }
            Ok(out)
        })
    }).await.map_err(|_| MessagesError::InvalidSelection)??;

    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit {
        ensure_directory(root).map_err(|_| MessagesError::Destination)?;
    }
    let start = audit.clone();
    let Some(output) = local_tools::pick(window.clone(), move |owner| {
        folder_picker::choose(owner, start.as_deref(), simplified_chinese)
    }).await.map_err(|_| MessagesError::Unavailable)? else {
        return Ok(None);
    };

    let app_write = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app_write.state::<Desktop>();
        let backup_root = if encrypted {
            desktop.encrypted_backups.batch_root(token).map_err(|_| MessagesError::InvalidSelection)?
        } else {
            content::plain_root(&desktop, token).map_err(MessagesError::from)?
        };
        let destination = batch::approved_destination(&backup_root, &output, audit.as_deref())
            .map_err(|_| MessagesError::Destination)?;
        let stopped = || stop.load(Ordering::Acquire);
        let mut results = Vec::with_capacity(raws.len());
        let mut cancelled = false;
        for raw in raws {
            let fallback_name = display_attachment_name(&raw);
            if stopped() {
                cancelled = true;
                results.push(AttachmentExportRow {
                    message_id: raw.message_id,
                    attachment_id: raw.attachment_id,
                    name: fallback_name,
                    status: AttachmentExportOutcome::Cancelled,
                });
                continue;
            }
            let Some((logical, name)) = resolve_attachment_path(raw.filename.as_deref(), raw.transfer_name.as_deref()) else {
                results.push(AttachmentExportRow {
                    message_id: raw.message_id,
                    attachment_id: raw.attachment_id,
                    name: fallback_name,
                    status: AttachmentExportOutcome::Unsupported,
                });
                continue;
            };
            let status = export_single_attachment(
                &desktop,
                token,
                encrypted,
                &backup_root,
                &destination,
                &logical,
                &name,
                &stopped,
            );
            if status == AttachmentExportOutcome::Cancelled {
                cancelled = true;
            }
            results.push(AttachmentExportRow {
                message_id: raw.message_id,
                attachment_id: raw.attachment_id,
                name,
                status,
            });
        }
        Ok(Some(AttachmentExportResult { cancelled, items: results }))
    }).await.map_err(|_| MessagesError::Unavailable)?
}

#[tauri::command]
pub(crate) async fn export_backup_messages(
    window: WebviewWindow,
    desktop: State<'_, Desktop>,
    token: Uuid,
    encrypted: bool,
    ids: Vec<i64>,
    format: MessagesExportFormat,
    simplified_chinese: bool,
) -> Result<Option<MessagesExportReceipt>, MessagesError> {
    if ids.is_empty() || ids.len() > MAX_EXPORT_ROWS || ids.iter().any(|&id| id <= 0) {
        return Err(MessagesError::InvalidSelection);
    }
    let unique: HashSet<i64> = ids.iter().copied().collect();
    if unique.len() != ids.len() {
        return Err(MessagesError::InvalidSelection);
    }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| MessagesError::Busy)?;
    let app_read = window.app_handle().clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let desktop = app_read.state::<Desktop>();
        with_messages_db(&desktop, token, encrypted, |db| query_messages_by_ids(db, &ids))
    }).await.map_err(|_| MessagesError::InvalidSelection)??;
    if selected.len() != unique.len() {
        return Err(MessagesError::InvalidSelection);
    }
    let payload = Zeroizing::new(match format {
        MessagesExportFormat::Csv => format_csv(&selected),
        MessagesExportFormat::Txt => format_txt(&selected),
    });
    let suggested = match format {
        MessagesExportFormat::Csv => "AEiOU-Messages.csv",
        MessagesExportFormat::Txt => "AEiOU-Messages.txt",
    };

    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit {
        ensure_directory(root).map_err(|_| MessagesError::Destination)?;
    }
    let start = audit.clone();
    let Some(target) = local_tools::pick(window.clone(), move |owner| {
        folder_picker::save_file(owner, start.as_deref(), simplified_chinese, suggested)
    }).await.map_err(|_| MessagesError::Unavailable)? else {
        return Ok(None);
    };

    let app_write = window.app_handle().clone();
    let selected_count = selected.len();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app_write.state::<Desktop>();
        let backup_root = if encrypted {
            desktop.encrypted_backups.batch_root(token).map_err(|_| MessagesError::InvalidSelection)?
        } else {
            content::plain_root(&desktop, token).map_err(MessagesError::from)?
        };
        let parent = target.parent().ok_or(MessagesError::Destination)?;
        let name = target.file_name().and_then(|n| n.to_str()).filter(|n| windows_component(n))
            .ok_or(MessagesError::Destination)?;
        let directory = batch::approved_destination(&backup_root, parent, audit.as_deref())
            .map_err(|_| MessagesError::Destination)?;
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
            ExtractError::Exists => MessagesError::Exists,
            ExtractError::InvalidDestination => MessagesError::Destination,
            _ => MessagesError::Unavailable,
        })?;
        let sha256 = serde_json::to_value(&extracted).ok()
            .and_then(|v| v.get("sha256").and_then(|s| s.as_str()).map(str::to_owned))
            .unwrap_or_default();
        Ok(Some(MessagesExportReceipt { name: name.to_owned(), count: selected_count, sha256 }))
    }).await.map_err(|_| MessagesError::Unavailable)?
}

fn with_messages_db<T>(
    desktop: &Desktop,
    token: Uuid,
    encrypted: bool,
    action: impl FnOnce(&Connection) -> Result<T, ContentError>,
) -> Result<T, MessagesError> {
    if encrypted {
        desktop.encrypted_backups.read_encrypted_sqlite(token, DOMAIN, DATABASE, MAX_DB, action)
            .map_err(MessagesError::from)
    } else {
        let root = content::plain_root(desktop, token).map_err(MessagesError::from)?;
        let (db, _pin) = content::open_readonly_sqlite(&root, DOMAIN, DATABASE, MAX_DB)
            .map_err(MessagesError::from)?;
        action(&db).map_err(MessagesError::from)
    }
}

struct MessageSchema {
    has_service: bool,
    has_handle: bool,
    has_attach_join: bool,
    has_attachment_table: bool,
    has_attach_transfer_name: bool,
    has_attach_mime: bool,
    has_attach_total_bytes: bool,
    has_cache_attach: bool,
}

fn inspect_schema(db: &Connection) -> Result<MessageSchema, ContentError> {
    if !content::has_table(db, "message")? {
        return Err(ContentError::Unsupported);
    }
    let cols = content::table_columns(db, "message")?;
    for required in ["text", "is_from_me", "date"] {
        if !cols.contains(required) {
            return Err(ContentError::Unsupported);
        }
    }
    let has_handle = cols.contains("handle_id")
        && content::has_table(db, "handle")?
        && content::table_columns(db, "handle")?.contains("id");
    let has_attach_join = content::has_table(db, "message_attachment_join")?
        && {
            let jcols = content::table_columns(db, "message_attachment_join")?;
            jcols.contains("message_id") && jcols.contains("attachment_id")
        };
    let attach_cols = if has_attach_join && content::has_table(db, "attachment")? {
        content::table_columns(db, "attachment")?
    } else {
        HashSet::new()
    };
    let has_attachment_table = has_attach_join && attach_cols.contains("filename");
    Ok(MessageSchema {
        has_service: cols.contains("service"),
        has_handle,
        has_attach_join,
        has_attachment_table,
        has_attach_transfer_name: attach_cols.contains("transfer_name"),
        has_attach_mime: attach_cols.contains("mime_type"),
        has_attach_total_bytes: attach_cols.contains("total_bytes"),
        has_cache_attach: cols.contains("cache_has_attachments"),
    })
}

fn build_select_sql(schema: &MessageSchema, text_limit: usize) -> (String, String, String, String) {
    let service_expr = if schema.has_service { "m.service" } else { "NULL" };
    let join_clause = if schema.has_handle { "LEFT JOIN handle h ON h.ROWID = m.handle_id" } else { "" };
    let contact_expr = if schema.has_handle { "coalesce(h.id, '')" } else { "''" };
    let attach_expr = if schema.has_attach_join {
        "(SELECT count(*) FROM message_attachment_join maj WHERE maj.message_id = m.ROWID)"
    } else if schema.has_cache_attach {
        "CASE WHEN coalesce(m.cache_has_attachments, 0) <> 0 THEN 1 ELSE 0 END"
    } else {
        "0"
    };
    let mut search_parts = vec!["instr(lower(coalesce(m.text, '')), lower(?1)) > 0".to_owned()];
    if schema.has_handle {
        search_parts.push("instr(lower(coalesce(h.id, '')), lower(?1)) > 0".to_owned());
    }
    if schema.has_service {
        search_parts.push("instr(lower(coalesce(m.service, '')), lower(?1)) > 0".to_owned());
    }
    if schema.has_attachment_table {
        let mut att_match = vec!["instr(lower(coalesce(a.filename, '')), lower(?1)) > 0"];
        if schema.has_attach_transfer_name {
            att_match.push("instr(lower(coalesce(a.transfer_name, '')), lower(?1)) > 0");
        }
        if schema.has_attach_mime {
            att_match.push("instr(lower(coalesce(a.mime_type, '')), lower(?1)) > 0");
        }
        search_parts.push(format!(
            "EXISTS(SELECT 1 FROM message_attachment_join maj JOIN attachment a ON a.ROWID = maj.attachment_id WHERE maj.message_id = m.ROWID AND ({}))",
            att_match.join(" OR ")
        ));
    }
    let search_clause = format!("(?1 = '' OR ({}))", search_parts.join(" OR "));
    let base_where = if schema.has_attach_join {
        "m.is_from_me IN (0,1) AND ((typeof(m.text)='text' AND length(trim(replace(m.text, char(65532), '')))>0) OR EXISTS(SELECT 1 FROM message_attachment_join maj WHERE maj.message_id = m.ROWID))"
    } else {
        "typeof(m.text)='text' AND length(trim(m.text))>0 AND m.is_from_me IN (0,1)"
    };
    let select_cols = format!(
        "m.ROWID, substr(coalesce(m.text, ''), 1, {text_limit}), m.is_from_me, {service_expr}, m.date, length(coalesce(m.text, '')) > {text_limit}, {contact_expr}, {attach_expr}"
    );
    (select_cols, join_clause.to_owned(), base_where.to_owned(), search_clause)
}

fn strip_object_replacement(value: Option<String>, max_chars: usize) -> String {
    let cleaned = value.as_deref().unwrap_or_default().replace('\u{FFFC}', "");
    content::clean_body_text(Some(cleaned), max_chars)
}

fn map_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRow> {
    let service: Option<String> = row.get(3)?;
    let raw_date = row.get::<_, Option<i64>>(4).ok().flatten();
    let contact = content::clean_inline_text(row.get::<_, Option<String>>(6).ok().flatten(), 160);
    let attach_raw: i64 = row.get(7).unwrap_or(0);
    let attachment_count = u32::try_from(attach_raw.max(0)).unwrap_or(u32::MAX);
    let text = strip_object_replacement(row.get::<_, Option<String>>(1)?, MAX_EXPORT_TEXT_CHARS);
    let attachment_only = text.is_empty() && attachment_count > 0;
    Ok(MessageRow {
        id: row.get(0)?,
        text,
        contact,
        outgoing: row.get(2)?,
        service: match service.as_deref() {
            Some("SMS") => Some("SMS"),
            Some("iMessage") => Some("iMessage"),
            _ => None,
        },
        time_unix_ms: raw_date.and_then(to_unix_ms),
        truncated: row.get(5)?,
        attachment_count,
        attachment_only,
        attachments: Vec::new(),
    })
}

fn query_messages_page(db: &Connection, query: &str, page: u64) -> Result<MessagePage, ContentError> {
    let schema = inspect_schema(db)?;
    let (select_cols, join_clause, base_where, search_clause) = build_select_sql(&schema, 1000);
    let count_all_sql = format!("SELECT count(*) FROM message m WHERE {base_where}");
    let total_all: u64 = db.query_row(&count_all_sql, [], |r| r.get::<_, i64>(0))
        .map_err(map_sqlite_error)?
        .max(0) as u64;

    let count_sql = format!("SELECT count(*) FROM message m {join_clause} WHERE {base_where} AND {search_clause}");
    let total: u64 = db.query_row(&count_sql, [query], |r| r.get::<_, i64>(0))
        .map_err(map_sqlite_error)?
        .max(0) as u64;

    let offset = page.saturating_mul(PAGE_SIZE);
    let page_sql = format!(
        "SELECT {select_cols} FROM message m {join_clause} WHERE {base_where} AND {search_clause}
         ORDER BY m.date DESC, m.ROWID DESC LIMIT ?2 OFFSET ?3"
    );
    let mut stmt = db.prepare(&page_sql).map_err(map_sqlite_error)?;
    let entries = stmt
        .query_map(params![query, PAGE_SIZE as i64, offset as i64], map_message_row)
        .map_err(map_sqlite_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(map_sqlite_error)?;

    Ok(MessagePage {
        entries,
        total,
        total_all,
        page,
        page_size: PAGE_SIZE,
        has_attachment_metadata: schema.has_attach_join || schema.has_cache_attach,
    })
}

fn query_page_attachments(db: &Connection, message_ids: &[i64]) -> Result<Vec<RawAttachment>, ContentError> {
    if message_ids.is_empty() {
        return Ok(Vec::new());
    }
    let schema = inspect_schema(db)?;
    if !schema.has_attachment_table {
        return Ok(Vec::new());
    }
    let transfer_expr = if schema.has_attach_transfer_name { "a.transfer_name" } else { "NULL" };
    let mime_expr = if schema.has_attach_mime { "a.mime_type" } else { "NULL" };
    let bytes_expr = if schema.has_attach_total_bytes { "a.total_bytes" } else { "NULL" };
    let placeholders = std::iter::repeat("?").take(message_ids.len()).collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT maj.message_id, a.ROWID, a.filename, {transfer_expr}, {mime_expr}, {bytes_expr}
         FROM message_attachment_join maj
         JOIN attachment a ON a.ROWID = maj.attachment_id
         WHERE maj.message_id IN ({placeholders}) AND a.ROWID > 0
         ORDER BY maj.message_id, a.ROWID"
    );
    let mut stmt = db.prepare(&sql).map_err(map_sqlite_error)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(message_ids.iter()), map_raw_attachment)
        .map_err(map_sqlite_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(map_sqlite_error)?;
    Ok(rows)
}

fn query_single_attachment(db: &Connection, message_id: i64, attachment_id: i64) -> Result<RawAttachment, ContentError> {
    let schema = inspect_schema(db)?;
    if !schema.has_attachment_table {
        return Err(ContentError::Unsupported);
    }
    let transfer_expr = if schema.has_attach_transfer_name { "a.transfer_name" } else { "NULL" };
    let mime_expr = if schema.has_attach_mime { "a.mime_type" } else { "NULL" };
    let bytes_expr = if schema.has_attach_total_bytes { "a.total_bytes" } else { "NULL" };
    let sql = format!(
        "SELECT maj.message_id, a.ROWID, a.filename, {transfer_expr}, {mime_expr}, {bytes_expr}
         FROM message_attachment_join maj
         JOIN attachment a ON a.ROWID = maj.attachment_id
         WHERE maj.message_id = ?1 AND maj.attachment_id = ?2
         LIMIT 1"
    );
    db.query_row(&sql, params![message_id, attachment_id], map_raw_attachment)
        .map_err(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => ContentError::InvalidSelection,
            other => map_sqlite_error(other),
        })
}

fn map_raw_attachment(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawAttachment> {
    let total_raw = row.get::<_, Option<i64>>(5).ok().flatten();
    Ok(RawAttachment {
        message_id: row.get(0)?,
        attachment_id: row.get(1)?,
        filename: row.get::<_, Option<String>>(2).ok().flatten(),
        transfer_name: row.get::<_, Option<String>>(3).ok().flatten(),
        mime_type: content::clean_inline_text(row.get::<_, Option<String>>(4).ok().flatten(), 120),
        total_bytes: total_raw.filter(|&v| v >= 0).map(|v| v as u64),
    })
}

fn resolve_attachment_path(raw_filename: Option<&str>, transfer_name: Option<&str>) -> Option<(String, String)> {
    let raw = raw_filename?.trim();
    if raw.len() > 512 || raw.contains('\\') || raw.chars().any(char::is_control) {
        return None;
    }
    let tail = raw
        .strip_prefix("~/Library/SMS/Attachments/")
        .or_else(|| raw.strip_prefix("/var/mobile/Library/SMS/Attachments/"))
        .or_else(|| raw.strip_prefix("Library/SMS/Attachments/"))?;
    if tail.is_empty() {
        return None;
    }
    let mut last_seg = None;
    for seg in tail.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.') || !windows_component(seg) {
            return None;
        }
        last_seg = Some(seg);
    }
    let fallback = last_seg?;
    let export_name = transfer_name
        .map(str::trim)
        .filter(|name| {
            !name.is_empty()
                && !name.contains(['/', '\\'])
                && !name.starts_with('.')
                && !name.chars().any(char::is_control)
                && windows_component(name)
        })
        .unwrap_or(fallback);
    Some((format!("Library/SMS/Attachments/{tail}"), export_name.to_owned()))
}

fn display_attachment_name(raw: &RawAttachment) -> String {
    let candidate = raw
        .transfer_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| raw.filename.as_deref().and_then(|p| p.rsplit(['/', '\\']).next()));
    let cleaned = content::clean_inline_text(candidate.map(str::to_owned), 120);
    if cleaned.is_empty() {
        format!("attachment-{}", raw.attachment_id)
    } else {
        cleaned
    }
}

fn is_previewable_image(name: &str, mime_type: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let supported_ext = matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg" | "heic" | "heif"));
    if !supported_ext {
        return false;
    }
    let lower_mime = mime_type.to_ascii_lowercase();
    !(lower_mime.starts_with("video/") || lower_mime.starts_with("audio/") || lower_mime.starts_with("application/"))
}

fn resolve_attachment_for_listing(
    desktop: &Desktop,
    token: Uuid,
    encrypted: bool,
    raw: &RawAttachment,
) -> MessageAttachment {
    let fallback_name = display_attachment_name(raw);
    let Some((logical, name)) = resolve_attachment_path(raw.filename.as_deref(), raw.transfer_name.as_deref()) else {
        return MessageAttachment {
            id: raw.attachment_id,
            name: fallback_name,
            mime_type: raw.mime_type.clone(),
            size_bytes: raw.total_bytes,
            status: AttachmentStatus::Unsupported,
            previewable: false,
        };
    };

    let (status, size_bytes) = if encrypted {
        probe_encrypted_attachment(desktop, token, &logical, raw.total_bytes)
    } else {
        probe_plain_attachment(desktop, token, &logical, raw.total_bytes)
    };
    let previewable = status == AttachmentStatus::Available && is_previewable_image(&name, &raw.mime_type);
    MessageAttachment {
        id: raw.attachment_id,
        name,
        mime_type: raw.mime_type.clone(),
        size_bytes,
        status,
        previewable,
    }
}

fn probe_encrypted_attachment(
    desktop: &Desktop,
    token: Uuid,
    logical: &str,
    hint_size: Option<u64>,
) -> (AttachmentStatus, Option<u64>) {
    for domain in ATTACHMENT_DOMAINS {
        match desktop.encrypted_backups.lookup_manifest_entry(token, domain, logical) {
            Ok((id, record)) => {
                return match desktop.encrypted_backups.probe_library(
                    token,
                    &id,
                    record.as_deref().map(Vec::as_slice),
                    MAX_ATTACHMENT_EXPORT_BYTES,
                ) {
                    Ok((size, true)) => (AttachmentStatus::TooLarge, Some(size)),
                    Ok((size, false)) => (AttachmentStatus::Available, Some(size)),
                    Err(ExtractError::MissingFiles) => (AttachmentStatus::Missing, hint_size),
                    Err(ExtractError::Corrupt) => (AttachmentStatus::Corrupt, hint_size),
                    Err(_) => (AttachmentStatus::Unsupported, hint_size),
                };
            }
            Err(ExtractError::MissingFiles) => continue,
            Err(ExtractError::Corrupt) => return (AttachmentStatus::Corrupt, hint_size),
            Err(_) => return (AttachmentStatus::Unsupported, hint_size),
        }
    }
    (AttachmentStatus::Missing, hint_size)
}

fn probe_plain_attachment(
    desktop: &Desktop,
    token: Uuid,
    logical: &str,
    hint_size: Option<u64>,
) -> (AttachmentStatus, Option<u64>) {
    let Ok(root) = content::plain_root(desktop, token) else {
        return (AttachmentStatus::Unsupported, hint_size);
    };
    for domain in ATTACHMENT_DOMAINS {
        match extract::manifest_entry(&root, domain, logical) {
            Ok(Some((id, record))) => {
                let attrs = record.as_deref().and_then(encrypted::format::file_attributes);
                if let Some(a) = &attrs {
                    if a.mode.is_some_and(|m| m & 0o170000 != 0o100000) {
                        return (AttachmentStatus::Unsupported, hint_size);
                    }
                    if a.bytes.is_some_and(|b| b > MAX_ATTACHMENT_EXPORT_BYTES) {
                        return (AttachmentStatus::TooLarge, a.bytes);
                    }
                }
                return match extract::open_payload(&root, &id) {
                    Ok(payload) => match payload.file.metadata() {
                        Ok(meta) => {
                            let len = meta.len();
                            if len > MAX_ATTACHMENT_EXPORT_BYTES {
                                (AttachmentStatus::TooLarge, Some(len))
                            } else if attrs.as_ref().and_then(|a| a.bytes).is_some_and(|b| b != len) {
                                (AttachmentStatus::Corrupt, Some(len))
                            } else {
                                (AttachmentStatus::Available, Some(len))
                            }
                        }
                        Err(_) => (AttachmentStatus::Corrupt, hint_size),
                    },
                    Err(ExtractError::MissingFiles) => (AttachmentStatus::Missing, hint_size),
                    Err(_) => (AttachmentStatus::Corrupt, hint_size),
                };
            }
            Ok(None) => continue,
            Err(_) => return (AttachmentStatus::Unsupported, hint_size),
        }
    }
    (AttachmentStatus::Missing, hint_size)
}

fn read_attachment_preview_bytes(
    desktop: &Desktop,
    token: Uuid,
    encrypted: bool,
    logical: &str,
) -> Result<Zeroizing<Vec<u8>>, MessagesError> {
    if encrypted {
        for domain in ATTACHMENT_DOMAINS {
            match desktop.encrypted_backups.lookup_manifest_entry(token, domain, logical) {
                Ok((id, record)) => {
                    let (_, body) = desktop.encrypted_backups.preview_library(
                        token,
                        &id,
                        record.as_deref().map(Vec::as_slice),
                        MAX_ATTACHMENT_PREVIEW_BYTES,
                    ).map_err(|err| match err {
                        ExtractError::MissingFiles => MessagesError::Missing,
                        ExtractError::Corrupt => MessagesError::Damaged,
                        _ => MessagesError::Unsupported,
                    })?;
                    return body.ok_or(MessagesError::TooLarge);
                }
                Err(ExtractError::MissingFiles) => continue,
                Err(ExtractError::Corrupt) => return Err(MessagesError::Damaged),
                Err(_) => return Err(MessagesError::Unsupported),
            }
        }
        Err(MessagesError::Missing)
    } else {
        let root = content::plain_root(desktop, token).map_err(MessagesError::from)?;
        for domain in ATTACHMENT_DOMAINS {
            match extract::manifest_entry(&root, domain, logical) {
                Ok(Some((id, record))) => {
                    let attrs = record.as_deref().and_then(encrypted::format::file_attributes);
                    if attrs.as_ref().and_then(|a| a.mode).is_some_and(|m| m & 0o170000 != 0o100000) {
                        return Err(MessagesError::Unsupported);
                    }
                    if attrs.as_ref().and_then(|a| a.bytes).is_some_and(|b| b > MAX_ATTACHMENT_PREVIEW_BYTES) {
                        return Err(MessagesError::TooLarge);
                    }
                    let mut payload = extract::open_payload(&root, &id).map_err(|err| match err {
                        ExtractError::MissingFiles => MessagesError::Missing,
                        _ => MessagesError::Damaged,
                    })?;
                    let len = payload.file.metadata().map_err(|_| MessagesError::Damaged)?.len();
                    if len > MAX_ATTACHMENT_PREVIEW_BYTES {
                        return Err(MessagesError::TooLarge);
                    }
                    if attrs.as_ref().and_then(|a| a.bytes).is_some_and(|b| b != len) {
                        return Err(MessagesError::Damaged);
                    }
                    let mut buf = Zeroizing::new(Vec::with_capacity(len as usize));
                    payload.file.by_ref().take(MAX_ATTACHMENT_PREVIEW_BYTES + 1).read_to_end(&mut buf)
                        .map_err(|_| MessagesError::Damaged)?;
                    if buf.len() as u64 != len {
                        return Err(MessagesError::Damaged);
                    }
                    if let Some(expected) = attrs.and_then(|a| a.digest) {
                        let mut ctx = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
                        ctx.update(&buf);
                        if ctx.finish().as_ref() != expected {
                            return Err(MessagesError::Damaged);
                        }
                    }
                    return Ok(buf);
                }
                Ok(None) => continue,
                Err(_) => return Err(MessagesError::Unsupported),
            }
        }
        Err(MessagesError::Missing)
    }
}

fn export_single_attachment(
    desktop: &Desktop,
    token: Uuid,
    encrypted: bool,
    backup_root: &Destination,
    destination: &Destination,
    logical: &str,
    name: &str,
    stopped: &impl Fn() -> bool,
) -> AttachmentExportOutcome {
    if encrypted {
        for domain in ATTACHMENT_DOMAINS {
            match desktop.encrypted_backups.lookup_manifest_entry(token, domain, logical) {
                Ok((id, record)) => {
                    let rec = record.as_deref().map(Vec::as_slice);
                    match desktop.encrypted_backups.probe_library(token, &id, rec, MAX_ATTACHMENT_EXPORT_BYTES) {
                        Ok((_, true)) => return AttachmentExportOutcome::TooLarge,
                        Ok((_, false)) => {}
                        Err(ExtractError::MissingFiles) => return AttachmentExportOutcome::Missing,
                        Err(ExtractError::Corrupt) => return AttachmentExportOutcome::Corrupt,
                        Err(ExtractError::InvalidSelection) => return AttachmentExportOutcome::Unsupported,
                        Err(_) => return AttachmentExportOutcome::Failed,
                    }
                    return match desktop.encrypted_backups.save_library(token, &id, rec, destination, name, stopped) {
                        Ok(()) => AttachmentExportOutcome::Saved,
                        Err(ExtractError::Exists) => AttachmentExportOutcome::Exists,
                        Err(ExtractError::MissingFiles) => AttachmentExportOutcome::Missing,
                        Err(ExtractError::Corrupt) => AttachmentExportOutcome::Corrupt,
                        Err(ExtractError::Cancelled) => AttachmentExportOutcome::Cancelled,
                        Err(ExtractError::InvalidSelection) => AttachmentExportOutcome::Unsupported,
                        Err(_) => AttachmentExportOutcome::Failed,
                    };
                }
                Err(ExtractError::MissingFiles) => continue,
                Err(ExtractError::Corrupt) => return AttachmentExportOutcome::Corrupt,
                Err(_) => return AttachmentExportOutcome::Unsupported,
            }
        }
        AttachmentExportOutcome::Missing
    } else {
        for domain in ATTACHMENT_DOMAINS {
            match extract::manifest_entry(backup_root, domain, logical) {
                Ok(Some((id, record))) => {
                    let attrs = record.as_deref().and_then(encrypted::format::file_attributes);
                    if attrs.as_ref().and_then(|a| a.mode).is_some_and(|m| m & 0o170000 != 0o100000) {
                        return AttachmentExportOutcome::Unsupported;
                    }
                    if attrs.as_ref().and_then(|a| a.bytes).is_some_and(|b| b > MAX_ATTACHMENT_EXPORT_BYTES) {
                        return AttachmentExportOutcome::TooLarge;
                    }
                    let payload = match extract::open_payload(backup_root, &id) {
                        Ok(p) => p,
                        Err(ExtractError::MissingFiles) => return AttachmentExportOutcome::Missing,
                        Err(_) => return AttachmentExportOutcome::Corrupt,
                    };
                    let Ok(meta) = payload.file.metadata() else {
                        return AttachmentExportOutcome::Corrupt;
                    };
                    if meta.len() > MAX_ATTACHMENT_EXPORT_BYTES {
                        return AttachmentExportOutcome::TooLarge;
                    }
                    if attrs.as_ref().and_then(|a| a.bytes).is_some_and(|b| b != meta.len()) {
                        return AttachmentExportOutcome::Corrupt;
                    }
                    return match extract::write_verified(
                        destination,
                        name,
                        stopped,
                        |out| extract::copy_source_with_digest(&payload.file, out, stopped, attrs.and_then(|a| a.digest)),
                        |stage, final_path| {
                            content::verify_session_active(desktop, token, false)?;
                            extract::publish(stage, final_path)
                        },
                    ) {
                        Ok(_) => AttachmentExportOutcome::Saved,
                        Err(ExtractError::Exists) => AttachmentExportOutcome::Exists,
                        Err(ExtractError::MissingFiles) => AttachmentExportOutcome::Missing,
                        Err(ExtractError::Corrupt) => AttachmentExportOutcome::Corrupt,
                        Err(ExtractError::Cancelled) => AttachmentExportOutcome::Cancelled,
                        Err(ExtractError::InvalidSelection) => AttachmentExportOutcome::Unsupported,
                        Err(_) => AttachmentExportOutcome::Failed,
                    };
                }
                Ok(None) => continue,
                Err(_) => return AttachmentExportOutcome::Unsupported,
            }
        }
        AttachmentExportOutcome::Missing
    }
}

fn query_messages_by_ids(db: &Connection, ids: &[i64]) -> Result<Vec<MessageRow>, ContentError> {
    let schema = inspect_schema(db)?;
    let (select_cols, join_clause, base_where, _) = build_select_sql(&schema, MAX_EXPORT_TEXT_CHARS);
    let placeholders = std::iter::repeat("?").take(ids.len()).collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT {select_cols} FROM message m {join_clause}
         WHERE {base_where} AND m.ROWID IN ({placeholders})
         ORDER BY m.date DESC, m.ROWID DESC"
    );
    let mut stmt = db.prepare(&sql).map_err(map_sqlite_error)?;
    let entries = stmt
        .query_map(rusqlite::params_from_iter(ids.iter()), map_message_row)
        .map_err(map_sqlite_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(map_sqlite_error)?;
    Ok(entries)
}

fn format_csv(entries: &[MessageRow]) -> Vec<u8> {
    let mut out = String::from("Id,TimeUTC,Direction,Service,Contact,Attachments,Text\r\n");
    for item in entries {
        let time = item.time_unix_ms.map(content::format_utc_iso).unwrap_or_default();
        let direction = if item.outgoing { "Sent" } else { "Received" };
        let service = item.service.unwrap_or("");
        let body = if item.attachment_only { "[Attachment only]" } else { &item.text };
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\r\n",
            item.id,
            content::csv_cell(&time),
            direction,
            content::csv_cell(service),
            content::csv_cell(&item.contact),
            item.attachment_count,
            content::csv_cell(body),
        ));
    }
    out.into_bytes()
}

fn format_txt(entries: &[MessageRow]) -> Vec<u8> {
    let mut out = String::from("# AEiOU Backup Messages Export (Plain-text only; media attachments are not exported)\r\n\r\n");
    for item in entries {
        let time = item.time_unix_ms.map(content::format_utc_iso).unwrap_or_else(|| "Unknown".to_owned());
        let direction = if item.outgoing { "Sent" } else { "Received" };
        let service = item.service.unwrap_or("Message");
        let contact = if item.contact.is_empty() { "-" } else { &item.contact };
        out.push_str(&format!("[{time}] {direction} ({service}) | {contact}"));
        if item.attachment_count > 0 {
            out.push_str(&format!(" | [Attachments: {} (not exported)]", item.attachment_count));
        }
        out.push_str("\r\n");
        let body = if item.attachment_only { "[Attachment only]" } else { &item.text };
        out.push_str(&body.replace('\n', "\r\n"));
        out.push_str("\r\n\r\n");
    }
    out.into_bytes()
}

fn messages(db: &Connection) -> Result<Listing, ContentError> {
    content::require_table(db, "message")?;
    let mut statement = db.prepare(
        "SELECT substr(text,1,1000), is_from_me, service, date, length(text)>1000
         FROM message WHERE typeof(text)='text' AND length(trim(text))>0
           AND is_from_me IN (0,1) ORDER BY date DESC, rowid DESC LIMIT ?1"
    )?;
    let mut entries = statement.query_map([(MAX_MESSAGES + 1) as u32], |row| {
        let service: Option<String> = row.get(2)?;
        let raw_date = row.get::<_, Option<i64>>(3).ok().flatten();
        Ok(Message {
            text: row.get(0)?, outgoing: row.get(1)?,
            service: match service.as_deref() { Some("SMS") => Some("SMS"), Some("iMessage") => Some("iMessage"), _ => None },
            time_unix_ms: raw_date.and_then(to_unix_ms), truncated: row.get(4)?,
        })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let limited = entries.len() > MAX_MESSAGES;
    entries.truncate(MAX_MESSAGES);
    Ok(Listing { entries, limited })
}

fn to_unix_ms(raw: i64) -> Option<i64> {
    // Older backups store Apple epoch seconds. Current backups store nanoseconds.
    let seconds = match raw {
        1..=3_000_000_000 => raw,
        1_000_000_000_000_000..=3_000_000_000_000_000_000 => raw / 1_000_000_000,
        _ => return None,
    };
    (seconds > 0).then_some((seconds + 978_307_200) * 1000)
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let root = data.join(super::external::AUDIT_DIRECTORY);
    for (name, sample) in [("Synthetic-Messages", true), ("Synthetic-Messages-Empty", false)] {
        content::create_fixture(&root, name, DOMAIN, DATABASE, |db| {
            db.execute_batch("CREATE TABLE message(text TEXT,is_from_me INTEGER,service TEXT,date INTEGER);")?;
            if sample {
                db.execute_batch("INSERT INTO message VALUES
                    ('Synthetic library opens at noon.',0,'SMS',725900500000000000),
                    ('I will bring the synthetic atlas.',1,'iMessage',725900600000000000),
                    (NULL,1,'iMessage',725900800000000000);")?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_plain_text_and_keeps_apple_epoch_units_separate() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE message(text TEXT,is_from_me INTEGER,service TEXT,date INTEGER);
            INSERT INTO message VALUES (NULL,1,'iMessage',725900600000000000),('Synthetic older',0,'SMS',725900500000000000),
            ('Synthetic sent',1,'iMessage',725900600000000000);").unwrap();
        let result = messages(&db).unwrap();
        assert_eq!(result.entries.len(), 2);
        assert!(result.entries[0].outgoing);
        assert_eq!(result.entries[1].text, "Synthetic older");
        assert_eq!(to_unix_ms(725900500), to_unix_ms(725900500000000000));
        assert_eq!(to_unix_ms(-1), None);
    }

    #[test]
    fn paginates_searches_detects_attachments_and_formats_csv_safely() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE handle(ROWID INTEGER PRIMARY KEY, id TEXT);
             CREATE TABLE message(ROWID INTEGER PRIMARY KEY, text TEXT, handle_id INTEGER, is_from_me INTEGER, service TEXT, date INTEGER, cache_has_attachments INTEGER);
             CREATE TABLE message_attachment_join(message_id INTEGER, attachment_id INTEGER);
             INSERT INTO handle VALUES (1, '+86-13800138000'), (2, 'alice@example.invalid');"
        ).unwrap();
        for i in 1..=65i64 {
            let text = match i {
                1 => "=SUM(1,2) formula test".to_owned(),
                2 => "  +cmd padded formula".to_owned(),
                10 => "Needle on page two".to_owned(),
                _ => format!("Synthetic msg #{i}"),
            };
            let handle = if i % 2 == 1 { 1 } else { 2 };
            db.execute(
                "INSERT INTO message VALUES (?1, ?2, ?3, ?4, 'SMS', ?5, 0)",
                params![i, text, handle, i % 2, 725_900_000_000_000_000 + i * 1_000_000_000],
            ).unwrap();
        }
        db.execute_batch("INSERT INTO message_attachment_join VALUES (65, 1), (65, 2);").unwrap();

        let p0 = query_messages_page(&db, "", 0).unwrap();
        assert_eq!(p0.total, 65);
        assert_eq!(p0.total_all, 65);
        assert_eq!(p0.entries.len(), 50);
        assert_eq!(p0.entries[0].id, 65);
        assert_eq!(p0.entries[0].attachment_count, 2);
        assert!(p0.has_attachment_metadata);

        let p1 = query_messages_page(&db, "", 1).unwrap();
        assert_eq!(p1.entries.len(), 15);
        assert_eq!(p1.entries[14].id, 1);

        let searched = query_messages_page(&db, "Needle on page two", 0).unwrap();
        assert_eq!(searched.total, 1);
        assert_eq!(searched.total_all, 65);
        assert_eq!(searched.entries[0].id, 10);

        let selected = query_messages_by_ids(&db, &[1, 2, 65]).unwrap();
        assert_eq!(selected.len(), 3);
        let csv = String::from_utf8(format_csv(&selected)).unwrap();
        assert!(csv.contains("'+86-13800138000"));
        assert!(csv.contains("'=SUM(1,2) formula test"));
        assert!(csv.contains("'+cmd padded formula"));
        assert_eq!(content::csv_cell("  +raw"), "'  +raw");
        let txt = String::from_utf8(format_txt(&selected)).unwrap();
        assert!(txt.contains("attachments are not exported"));
        assert!(txt.contains("[Attachments: 2 (not exported)]"));
    }

    #[test]
    fn resolves_safe_attachment_paths_includes_attachment_only_messages_and_rejects_traversal() {
        assert_eq!(
            resolve_attachment_path(Some("~/Library/SMS/Attachments/ab/12/photo.png"), Some("IMG_001.PNG")),
            Some(("Library/SMS/Attachments/ab/12/photo.png".to_owned(), "IMG_001.PNG".to_owned()))
        );
        assert_eq!(
            resolve_attachment_path(Some("/var/mobile/Library/SMS/Attachments/cd/34/doc.pdf"), None),
            Some(("Library/SMS/Attachments/cd/34/doc.pdf".to_owned(), "doc.pdf".to_owned()))
        );
        assert_eq!(resolve_attachment_path(Some("/etc/passwd"), None), None);
        assert_eq!(resolve_attachment_path(Some("~/Library/SMS/Attachments/../secret.png"), None), None);
        assert_eq!(resolve_attachment_path(Some("Library/SMS/Attachments/aa\\.png"), None), None);
        assert_eq!(resolve_attachment_path(Some("Library/SMS/Attachments/.hidden/a.png"), None), None);
        assert!(is_previewable_image("photo.PNG", "image/png"));
        assert!(!is_previewable_image("clip.mov", "video/quicktime"));
        assert!(!is_previewable_image("fake.png", "video/mp4"));

        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE handle(ROWID INTEGER PRIMARY KEY, id TEXT);
             CREATE TABLE message(ROWID INTEGER PRIMARY KEY, text TEXT, handle_id INTEGER, is_from_me INTEGER, service TEXT, date INTEGER);
             CREATE TABLE attachment(ROWID INTEGER PRIMARY KEY, filename TEXT, transfer_name TEXT, mime_type TEXT, total_bytes INTEGER);
             CREATE TABLE message_attachment_join(message_id INTEGER, attachment_id INTEGER);
             INSERT INTO handle VALUES (1, '+86-13800138000');
             INSERT INTO message VALUES (1, NULL, 1, 0, 'iMessage', 725900500000000000);
             INSERT INTO message VALUES (2, '\u{FFFC}', 1, 1, 'iMessage', 725900600000000000);
             INSERT INTO attachment VALUES (10, '~/Library/SMS/Attachments/aa/01/pic.png', 'ONLY_PIC.PNG', 'image/png', 123);
             INSERT INTO attachment VALUES (11, '/var/mobile/Library/SMS/Attachments/bb/02/doc.pdf', 'SPEC.PDF', 'application/pdf', 456);
             INSERT INTO message_attachment_join VALUES (1, 10), (2, 11);"
        ).unwrap();

        let page = query_messages_page(&db, "", 0).unwrap();
        assert_eq!(page.total, 2);
        assert!(page.entries[0].attachment_only);
        assert!(page.entries[1].attachment_only);
        let searched = query_messages_page(&db, "SPEC.PDF", 0).unwrap();
        assert_eq!(searched.total, 1);
        assert_eq!(searched.entries[0].id, 2);
        let atts = query_page_attachments(&db, &[1, 2]).unwrap();
        assert_eq!(atts.len(), 2);
        assert_eq!(atts[0].transfer_name.as_deref(), Some("ONLY_PIC.PNG"));
        assert_eq!(atts[1].mime_type, "application/pdf");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

mod ics;

use std::collections::HashSet;

use jiff::{Timestamp, civil::Date};
use rusqlite::{Connection, Row, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::windows_component};
use super::{batch, content::{self, Error}, extract::{self, ExtractError}};
use ics::{IcsEvent, Span, timestamp};

const DOMAIN: &str = "HomeDomain";
const PATH: &str = "Library/Calendar/Calendar.sqlitedb";
const MAX_DB: u64 = 64 * 1024 * 1024;
const PAGE_SIZE: usize = 50;
const MAX_EVENTS: usize = 20_000;
const MAX_EXPORT: usize = 500;

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum CalendarError {
    Source(Error),
    Action(ActionError),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ActionError { Exists, InvalidDates, UnsupportedEvent, Destination, Unavailable }

impl From<Error> for CalendarError {
    fn from(error: Error) -> Self { Self::Source(error) }
}
impl From<ActionError> for CalendarError {
    fn from(error: ActionError) -> Self { Self::Action(error) }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Filter { calendar: Option<String>, from: Option<String>, to: Option<String> }

#[derive(Clone, Copy)]
struct DateRange { from: Option<Date>, to: Option<Date> }

impl DateRange {
    fn parse(from: Option<String>, to: Option<String>) -> Result<Self, ActionError> {
        fn date(value: String) -> Result<Date, ActionError> {
            let parsed: Date = value.parse().map_err(|_| ActionError::InvalidDates)?;
            if parsed.year() < 1900 || parsed.to_string() != value { return Err(ActionError::InvalidDates); }
            Ok(parsed)
        }
        let range = Self { from: from.map(date).transpose()?, to: to.map(date).transpose()? };
        if range.from.zip(range.to).is_some_and(|(from, to)| from > to) { return Err(ActionError::InvalidDates); }
        Ok(range)
    }

    fn contains(self, span: &Span) -> bool {
        self.from.is_none_or(|from| span.last_day >= from) && self.to.is_none_or(|to| span.first_day <= to)
    }
}

#[derive(Serialize)]
struct Calendar { id: String, title: String }

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status { Ready, UnsupportedTime, UnsupportedRecurrence, UnsupportedText }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    id: String, calendar_id: Option<String>, title: String, start: Option<String>, end: Option<String>,
    start_zone: Option<String>, end_zone: Option<String>, all_day: bool, repeated: bool, status: Status,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    calendars: Vec<Calendar>, events: Vec<Event>, total: usize, page: usize, page_size: usize,
}

#[derive(Serialize)]
pub(crate) struct Receipt { name: String, count: usize, sha256: String }

#[tauri::command]
pub(crate) async fn backup_calendar_page(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, filter: Filter, page: usize,
) -> Result<Page, CalendarError> {
    let calendar = filter.calendar.map(|value| parse_id(&value)).transpose()?;
    let dates = DateRange::parse(filter.from, filter.to)?;
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let app = window.app_handle().clone();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        with_database(&desktop, token, encrypted, |store| store.page(calendar, dates, page))
    }).await.map_err(|_| ActionError::Unavailable)??)
}

#[tauri::command]
pub(crate) async fn export_backup_calendar(window: WebviewWindow, desktop: State<'_, Desktop>,
    token: Uuid, encrypted: bool, ids: Vec<String>, simplified_chinese: bool,
) -> Result<Option<Receipt>, CalendarError> {
    if ids.is_empty() || ids.len() > MAX_EXPORT { return Err(Error::InvalidSelection.into()); }
    let ids = ids.iter().map(|id| parse_id(id)).collect::<Result<Vec<_>, _>>()?;
    if ids.iter().collect::<HashSet<_>>().len() != ids.len() { return Err(Error::InvalidSelection.into()); }
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| Error::Busy)?;
    let app = window.app_handle().clone();
    let count = ids.len();
    let payload = tauri::async_runtime::spawn_blocking(move || {
        let desktop = app.state::<Desktop>();
        with_database(&desktop, token, encrypted, |store| {
            let Some(events) = store.ics_events(&ids)? else { return Ok(None); };
            Ok(Some(Zeroizing::new(ics::render(&events, Timestamp::now()))))
        })
    }).await.map_err(|_| ActionError::Unavailable)??.ok_or(ActionError::UnsupportedEvent)?;

    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(root) = &audit { ensure_directory(root).map_err(|_| ActionError::Destination)?; }
    let start = audit.clone();
    let Some(target) = local_tools::pick(window.clone(), move |owner| {
        folder_picker::save_file(owner, start.as_deref(), simplified_chinese, "AEiOU-Calendar.ics")
    }).await.map_err(|_| ActionError::Unavailable)? else { return Ok(None); };

    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let source = if encrypted {
            desktop.encrypted_backups.batch_root(token).map_err(|_| Error::InvalidSelection)?
        } else { content::plain_root(&desktop, token)? };
        let parent = target.parent().ok_or(ActionError::Destination)?;
        let name = target.file_name().and_then(|n| n.to_str()).filter(|n| windows_component(n))
            .filter(|n| n.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("ics")))
            .ok_or(ActionError::Destination)?;
        let directory = batch::approved_destination(&source, parent, audit.as_deref())
            .map_err(|_| ActionError::Destination)?;
        let result = extract::write_verified(&directory, name, &|| false,
            |out| extract::transfer(payload.as_bytes(), out, &|| false),
            |stage, path| {
                content::verify_session_active(&desktop, token, encrypted)?;
                extract::publish(stage, path)
            }).map_err(|error| match error {
                ExtractError::Exists => ActionError::Exists,
                ExtractError::InvalidDestination => ActionError::Destination,
                _ => ActionError::Unavailable,
            })?;
        Ok(Some(Receipt { name: name.to_owned(), count, sha256: result.sha256 }))
    }).await.map_err(|_| ActionError::Unavailable)?
}

fn parse_id(raw: &str) -> Result<i64, Error> {
    raw.parse::<i64>().ok().filter(|value| *value > 0).ok_or(Error::InvalidSelection)
}

fn with_database<T>(desktop: &Desktop, token: Uuid, encrypted: bool,
    action: impl FnOnce(Store<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    let run = |db: &Connection| action(Store::new(db)?);
    if encrypted {
        desktop.encrypted_backups.read_encrypted_snapshot_sqlite(token, DOMAIN, PATH, MAX_DB, true, run)
    } else {
        let root = content::plain_root(desktop, token)?;
        let (db, _pin) = content::open_snapshot_sqlite(&root, DOMAIN, PATH, MAX_DB, true)?;
        run(&db)
    }
}

struct RawEvent {
    id: i64, calendar: Option<i64>, title: String, title_fits: bool,
    start: Option<f64>, end: Option<f64>, start_zone: Option<String>, end_zone: Option<String>,
    all_day: Option<i64>, repeated: Option<i64>, original: Option<i64>,
}

impl RawEvent {
    fn span(&self) -> Option<Span> {
        let flag = self.all_day.filter(|value| matches!(*value, 0 | 1))?;
        Span::read(self.start?, self.end?, flag == 1, self.start_zone.as_deref(), self.end_zone.as_deref())
    }
}

fn real(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<f64>> {
    Ok(match row.get_ref(index)? {
        ValueRef::Real(value) => Some(value),
        ValueRef::Integer(value) => Some(value as f64),
        _ => None,
    })
}

fn read_event(row: &Row<'_>) -> rusqlite::Result<RawEvent> {
    Ok(RawEvent {
        id: row.get(0)?, calendar: row.get(1)?, title: content::clean_inline_text(row.get(2)?, 1024),
        title_fits: row.get(3)?, start: real(row, 4)?, end: real(row, 5)?,
        start_zone: row.get(6)?, end_zone: row.get(7)?, all_day: row.get(8)?,
        repeated: row.get(9)?, original: row.get(10)?,
    })
}

struct Store<'a> {
    db: &'a Connection,
    recurrence_owner: bool,
    recurrence_rules: bool,
    exception_dates: bool,
    has_description: bool,
}

fn columns(db: &Connection, name: &str) -> Result<HashSet<String>, Error> {
    if !content::has_table(db, name)? { return Ok(HashSet::new()); }
    Ok(content::table_columns(db, name)?.into_iter().map(|name| name.to_ascii_lowercase()).collect())
}

fn has(columns: &HashSet<String>, required: &[&str]) -> bool {
    required.iter().all(|name| columns.contains(*name))
}

impl<'a> Store<'a> {
    fn new(db: &'a Connection) -> Result<Self, Error> {
        let items = columns(db, "CalendarItem")?;
        if !has(&items, &["calendar_id", "calendar_scale", "summary", "start_date", "end_date", "start_tz", "end_tz",
            "all_day", "has_recurrences", "orig_item_id"])
            || !has(&columns(db, "Calendar")?, &["title"])
        {
            return Err(Error::Unsupported);
        }
        let rec = columns(db, "Recurrence")?;
        Ok(Self {
            db, recurrence_owner: rec.contains("owner_id"),
            recurrence_rules: has(&rec, &["owner_id", "frequency", "interval", "count", "end_date", "specifier"]),
            exception_dates: has(&columns(db, "ExceptionDate")?, &["owner_id", "date"]),
            has_description: items.contains("description"),
        })
    }

    fn read_events(&self, calendar: Option<i64>, id: Option<i64>) -> Result<Vec<RawEvent>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT ROWID, calendar_id, substr(summary,1,1024), COALESCE(length(summary),0)<=1024,
             start_date, end_date, substr(start_tz,1,101), substr(end_tz,1,101), all_day, has_recurrences, orig_item_id
             FROM CalendarItem WHERE ROWID>0 AND COALESCE(calendar_scale,'')=''
             AND (?1 IS NULL OR calendar_id=?1) AND (?2 IS NULL OR ROWID=?2)
             ORDER BY start_date,ROWID LIMIT ?3"
        )?;
        let values = stmt.query_map(params![calendar, id, MAX_EVENTS as i64 + 1], read_event)?
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() > MAX_EVENTS { return Err(Error::TooLarge); }
        Ok(values)
    }

    fn calendars(&self) -> Result<Vec<Calendar>, Error> {
        let mut stmt = self.db.prepare("SELECT ROWID, substr(title,1,256) FROM Calendar WHERE ROWID>0 ORDER BY title, ROWID LIMIT 1001")?;
        let result = stmt.query_map([], |row| Ok(Calendar {
            id: row.get::<_, i64>(0)?.to_string(),
            title: content::clean_inline_text(row.get(1)?, 256),
        }))?.collect::<Result<Vec<_>, _>>()?;
        if result.len() > 1000 { return Err(Error::TooLarge); }
        Ok(result)
    }

    fn page(&self, calendar: Option<i64>, dates: DateRange, number: usize) -> Result<Page, Error> {
        let mut selected = self.read_events(calendar, None)?;
        if dates.from.is_some() || dates.to.is_some() {
            selected.retain(|event| event.span().is_some_and(|span| dates.contains(&span)));
        }
        let total = selected.len();
        let page = number.min(total.saturating_sub(1) / PAGE_SIZE);
        let mut events = Vec::with_capacity(PAGE_SIZE);
        for raw in selected.into_iter().skip(page * PAGE_SIZE).take(PAGE_SIZE) {
            let span = raw.span();
            let (repeated, status) = self.display_status(&raw, span.as_ref())?;
            let (start, end, start_zone, end_zone) = match span {
                Some(span) => (Some(span.display_start), Some(span.display_end), span.start_zone, span.end_zone),
                None => (None, None, None, None),
            };
            events.push(Event {
                id: raw.id.to_string(), calendar_id: raw.calendar.map(|n| n.to_string()), title: raw.title,
                start, end, start_zone, end_zone, all_day: raw.all_day == Some(1), repeated, status,
            });
        }
        Ok(Page { calendars: self.calendars()?, events, total, page, page_size: PAGE_SIZE })
    }

    fn references_series(&self, raw: &RawEvent) -> Result<bool, Error> {
        if raw.repeated != Some(0) || raw.original.is_some_and(|id| id != 0) { return Ok(true); }
        Ok(self.recurrence_owner && self.db.query_row("SELECT EXISTS(SELECT 1 FROM Recurrence WHERE owner_id=?1)",
            [raw.id], |row| row.get::<_, bool>(0))?)
    }

    fn description_fits(&self, id: i64) -> Result<bool, Error> {
        Ok(!self.has_description || self.db.query_row(
            "SELECT COALESCE(length(description),0)<=16000 FROM CalendarItem WHERE ROWID=?1",
            [id], |row| row.get::<_, bool>(0))?)
    }

    fn display_status(&self, raw: &RawEvent, span: Option<&Span>) -> Result<(bool, Status), Error> {
        let repeated = self.references_series(raw)?;
        let Some(span) = span else { return Ok((repeated, Status::UnsupportedTime)); };
        let status = if repeated && self.recurrence(raw, span)?.is_none() { Status::UnsupportedRecurrence }
            else if !raw.title_fits || !self.description_fits(raw.id)? { Status::UnsupportedText }
            else { Status::Ready };
        Ok((repeated, status))
    }

    fn recurrence(&self, raw: &RawEvent, span: &Span) -> Result<Option<(String, Vec<Timestamp>)>, Error> {
        if !self.recurrence_rules || !self.exception_dates || !span.stable_recurrence_zone()
            || span.end <= span.start || raw.original.unwrap_or(0) != 0 || raw.repeated != Some(1)
        { return Ok(None); }

        if self.db.query_row("SELECT EXISTS(SELECT 1 FROM CalendarItem WHERE orig_item_id=?1)", [raw.id], |row| row.get::<_, bool>(0))? {
            return Ok(None);
        }
        let mut stmt = self.db.prepare("SELECT frequency, interval, count, end_date, substr(specifier,1,1) FROM Recurrence WHERE owner_id=?1 LIMIT 2")?;
        let mut rows = stmt.query([raw.id])?;
        let Some(row) = rows.next()? else { return Ok(None); };
        let frequency = match row.get::<_, Option<i64>>(0)? {
            Some(1) => "DAILY", Some(2) => "WEEKLY", _ => return Ok(None),
        };
        let interval = row.get::<_, Option<i64>>(1)?.unwrap_or(0);
        let count = row.get::<_, Option<i64>>(2)?.unwrap_or(0);
        let until = real(row, 3)?;
        if !row.get::<_, Option<String>>(4)?.unwrap_or_default().is_empty()
            || rows.next()?.is_some() || !(1..=366).contains(&interval) || !(0..=10000).contains(&count)
        { return Ok(None); }
        let mut rule = format!("FREQ={frequency};INTERVAL={interval}");
        if let Some(until) = until.filter(|value| *value != 0.0) {
            if count > 0 { return Ok(None); }
            let Some(time) = timestamp(until).filter(|value| span.valid_rule_date(*value)) else { return Ok(None); };
            rule.push_str(&format!(";UNTIL={}", span.stamp(time)));
        } else if count > 0 {
            rule.push_str(&format!(";COUNT={count}"));
        }
        let mut query = self.db.prepare("SELECT date FROM ExceptionDate WHERE owner_id=?1 ORDER BY date LIMIT 501")?;
        let mut dates = query.query([raw.id])?;
        let mut exceptions = Vec::new();
        while let Some(row) = dates.next()? {
            let Some(time) = real(row, 0)?.and_then(timestamp).filter(|value| span.valid_rule_date(*value)) else { return Ok(None); };
            if exceptions.len() == 500 { return Ok(None); }
            exceptions.push(time);
        }
        exceptions.dedup();
        Ok(Some((rule, exceptions)))
    }

    fn ics_events(&self, ids: &[i64]) -> Result<Option<Vec<IcsEvent>>, Error> {
        let mut events = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(raw) = self.read_events(None, Some(id))?.pop() else { return Ok(None); };
            let Some(span) = raw.span() else { return Ok(None); };
            if !raw.title_fits || !self.description_fits(id)? { return Ok(None); }
            let (rule, exceptions) = if self.references_series(&raw)? {
                let Some((rule, dates)) = self.recurrence(&raw, &span)? else { return Ok(None); };
                (Some(rule), dates)
            } else {
                (None, Vec::new())
            };
            let description = if self.has_description {
                content::clean_body_text(self.db.query_row(
                    "SELECT replace(replace(description,char(13)||char(10),char(10)),char(13),char(10)) FROM CalendarItem WHERE ROWID=?1",
                    [id], |row| row.get(0))?, 16000)
            } else { String::new() };
            events.push(IcsEvent { summary: raw.title, description, span, rule, exceptions });
        }
        Ok(Some(events))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_detached_recurrence_even_when_the_parent_rule_is_supported() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE Calendar(title);
             CREATE TABLE CalendarItem(calendar_id, summary, description, start_date, end_date, start_tz, end_tz,
                all_day, calendar_scale, has_recurrences, orig_item_id);
             CREATE TABLE Recurrence(owner_id, frequency, interval, count, end_date, specifier);
             CREATE TABLE ExceptionDate(owner_id, date);
             INSERT INTO CalendarItem VALUES (1,'Daily',NULL,100000,103600,'UTC','UTC',0,NULL,1,0);
             INSERT INTO Recurrence VALUES (1,1,1,5,NULL,NULL);"
        ).unwrap();
        let store = Store::new(&db).unwrap();
        assert!(store.ics_events(&[1]).unwrap().is_some());
        db.execute("INSERT INTO CalendarItem VALUES (1,'Moved',NULL,110000,113600,'UTC','UTC',0,NULL,0,1)", [])
            .unwrap();
        assert!(store.ics_events(&[1]).unwrap().is_none());
        assert!(store.ics_events(&[2]).unwrap().is_none());
    }
}

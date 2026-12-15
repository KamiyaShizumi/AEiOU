// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::HashSet, fs, io, path::Path, sync::Arc};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{BackupInspection, batch, content, extract::{self, ExtractError}, storage};
use crate::{Desktop, ensure_directory, folder_picker, local_tools, media_destination::{Destination, windows_component}};

const DOMAIN: &str = "HomeDomain";
const LOGICAL_PATHS: [&str; 2] = [
    "Library/AddressBook/AddressBook.sqlitedb",
    "Library/AddressBook/backup/AddressBook.sqlitedb",
];
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const PAGE_SIZE: usize = 50;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ContactsError { Busy, InvalidSelection, Encrypted, Missing, Damaged, Unsupported, TooLarge, Exists, Destination, Unavailable }

impl From<content::Error> for ContactsError {
    fn from(error: content::Error) -> Self {
        match error {
            content::Error::Busy => Self::Busy,
            content::Error::Missing => Self::Missing,
            content::Error::Damaged => Self::Damaged,
            content::Error::Encrypted => Self::Encrypted,
            content::Error::TooLarge => Self::TooLarge,
            content::Error::Unsupported => Self::Unsupported,
            content::Error::InvalidDestination => Self::Destination,
            _ => Self::InvalidSelection,
        }
    }
}

#[derive(Default, Serialize)]
pub(crate) struct Contact {
    id: String,
    name: String,
    organization: String,
    phones: Vec<String>,
    emails: Vec<String>,
    #[serde(skip)]
    first: String,
    #[serde(skip)]
    last: String,
}

#[derive(Serialize)]
pub(crate) struct ContactsPage { entries: Vec<Contact>, total: usize, page_size: usize }

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ContactsExportFormat { Vcard, Csv }

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ContactsScope { Selected { ids: Vec<String> }, Matching { query: String } }

#[derive(Serialize)]
pub(crate) struct ContactsExportReceipt { name: String, count: usize, sha256: String }

fn root(desktop: &Desktop, token: Uuid, encrypted: bool) -> Result<Arc<Destination>, ContactsError> {
    if encrypted {
        desktop.encrypted_backups.batch_root(token).map_err(|_| ContactsError::InvalidSelection)
    } else {
        content::plain_root(desktop, token).map_err(ContactsError::from)
    }
}

fn with_db<T>(
    desktop: &Desktop, token: Uuid, encrypted: bool,
    action: impl FnOnce(&Connection) -> Result<T, content::Error>,
) -> Result<T, ContactsError> {
    if encrypted {
        let mut action = Some(action);
        for logical in LOGICAL_PATHS {
            let result = desktop.encrypted_backups.read_encrypted_sqlite(token, DOMAIN, logical, MAX_BYTES, |db| {
                action.take().ok_or(content::Error::InvalidSelection)?(db)
            });
            match result {
                Err(content::Error::Missing) if action.is_some() => continue,
                other => return other.map_err(ContactsError::from),
            }
        }
    } else {
        let root = root(desktop, token, false)?;
        for logical in LOGICAL_PATHS {
            match content::open_readonly_sqlite(&root, DOMAIN, logical, MAX_BYTES) {
                Ok((db, _pin)) => return action(&db).map_err(ContactsError::from),
                Err(content::Error::Missing) => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }
    Err(ContactsError::Missing)
}

#[tauri::command]
pub(crate) async fn backup_contacts_page(window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid,
    encrypted: bool, query: String, page: usize,
) -> Result<ContactsPage, ContactsError> {
    let query = Search::new(&query)?;
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ContactsError::Busy)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        with_db(&app.state::<Desktop>(), token, encrypted, |db| read_page(db, &query, page))
    }).await.map_err(|_| ContactsError::Unavailable)?
}

#[tauri::command]
pub(crate) async fn export_backup_contact_cards(window: WebviewWindow, desktop: State<'_, Desktop>, token: Uuid,
    encrypted: bool, scope: ContactsScope, format: ContactsExportFormat, simplified_chinese: bool,
) -> Result<Option<ContactsExportReceipt>, ContactsError> {
    let selection = match scope {
        ContactsScope::Selected { ids } => {
            let n = ids.len();
            let ids: HashSet<String> = ids.into_iter().collect();
            if n == 0 || ids.len() != n || ids.iter().any(|id| id.parse::<i64>().is_err()) {
                return Err(ContactsError::InvalidSelection);
            }
            Selection::Ids(ids)
        }
        ContactsScope::Matching { query } => Selection::Search(Search::new(&query)?),
    };
    let permit = desktop.backups.inspection.clone().try_acquire_owned().map_err(|_| ContactsError::Busy)?;
    let source = root(&desktop, token, encrypted)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(audit) = &audit { ensure_directory(audit).map_err(|_| ContactsError::Destination)?; }
    let suggested = match format {
        ContactsExportFormat::Vcard => "AEiOU-Contacts.vcf",
        ContactsExportFormat::Csv => "AEiOU-Contacts.csv",
    };
    let start = audit.clone();
    let Some(target) = local_tools::pick(window.clone(), move |owner| {
        folder_picker::save_file(owner, start.as_deref(), simplified_chinese, suggested)
    }).await.map_err(|_| ContactsError::Unavailable)? else { return Ok(None); };

    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let desktop = app.state::<Desktop>();
        let name = target.file_name().and_then(|n| n.to_str()).filter(|n| windows_component(n))
            .ok_or(ContactsError::Destination)?;
        let directory = batch::approved_destination(&source, target.parent().ok_or(ContactsError::Destination)?, audit.as_deref())
            .map_err(|_| ContactsError::Destination)?;
        let (payload, count) = with_db(&desktop, token, encrypted, |db| encode(db, &selection, &format))?;
        let extracted = extract::write_verified(&directory, name, &|| false,
            |out| extract::transfer(payload.as_bytes(), out, &|| false),
            |stage, path| {
                root(&desktop, token, encrypted).map_err(|_| ExtractError::Cancelled)?;
                extract::publish(stage, path)
            }).map_err(|error| match error {
                ExtractError::Exists => ContactsError::Exists,
                ExtractError::InvalidDestination => ContactsError::Destination,
                _ => ContactsError::Unavailable,
            })?;
        Ok(Some(ContactsExportReceipt { name: name.to_owned(), count, sha256: extracted.sha256 }))
    }).await.map_err(|_| ContactsError::Unavailable)?
}

struct Search { text: String, phone: String }

impl Search {
    fn new(query: &str) -> Result<Self, ContactsError> {
        let query = query.trim();
        if query.chars().count() > 160 || query.chars().any(char::is_control) {
            return Err(ContactsError::InvalidSelection);
        }
        let phone = if query.chars().all(|ch| ch.is_ascii_digit() || " +()-.".contains(ch)) {
            query.chars().filter(char::is_ascii_digit).collect()
        } else { String::new() };
        Ok(Self { text: query.to_lowercase(), phone })
    }

    fn matches(&self, contact: &Contact) -> bool {
        self.text.is_empty() || [contact.name.as_str(), contact.organization.as_str()].into_iter()
            .chain(contact.phones.iter().chain(&contact.emails).map(String::as_str))
            .any(|value| value.to_lowercase().contains(&self.text))
            || (!self.phone.is_empty() && contact.phones.iter().any(|phone| {
                phone.chars().filter(char::is_ascii_digit).collect::<String>().contains(&self.phone)
            }))
    }
}

enum Selection { Ids(HashSet<String>), Search(Search) }

fn read_page(db: &Connection, search: &Search, page: usize) -> Result<ContactsPage, content::Error> {
    let offset = page.saturating_mul(PAGE_SIZE);
    let mut result = ContactsPage { entries: Vec::new(), total: 0, page_size: PAGE_SIZE };
    visit(db, |row| {
        if search.matches(&row) {
            if result.total >= offset && result.entries.len() < PAGE_SIZE { result.entries.push(row); }
            result.total += 1;
        }
    })?;
    Ok(result)
}

fn visit(db: &Connection, mut emit: impl FnMut(Contact)) -> Result<(), content::Error> {
    if !content::has_table(db, "ABPerson")? { return Err(content::Error::Unsupported); }
    let multi = content::has_table(db, "ABMultiValue")?;
    let sql = if multi {
        "SELECT p.rowid,p.First,p.Last,p.Organization,m.property,m.value
         FROM main.ABPerson p LEFT JOIN main.ABMultiValue m ON m.record_id=p.rowid AND m.property IN (3,4)
         ORDER BY p.rowid,m.rowid"
    } else {
        "SELECT rowid,First,Last,Organization,NULL,NULL FROM main.ABPerson ORDER BY rowid"
    };
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query([])?;
    let mut contact = None::<(i64, Contact)>;
    let flush = |contact: Contact, emit: &mut dyn FnMut(Contact)| {
        if !contact.name.is_empty() || !contact.organization.is_empty()
            || !contact.phones.is_empty() || !contact.emails.is_empty() { emit(contact); }
    };
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let text = |idx| -> String {
            row.get_ref(idx).ok().and_then(|v| v.as_str().ok()).unwrap_or_default()
                .trim().chars().filter(|ch| !ch.is_control()).collect()
        };
        if contact.as_ref().map(|(old, _)| *old) != Some(id) {
            if let Some((_, prev)) = contact.take() { flush(prev, &mut emit); }
            let (first, last, organization) = (text(1), text(2), text(3));
            let name = [first.as_str(), last.as_str()].into_iter().filter(|v| !v.is_empty())
                .collect::<Vec<_>>().join(" ");
            contact = Some((id, Contact { id: id.to_string(), name, organization, first, last, ..Contact::default() }));
        }
        let value = text(5);
        if let Some((_, current)) = &mut contact && !value.is_empty() {
            match row.get::<_, Option<i64>>(4)? {
                Some(3) => current.phones.push(value),
                Some(4) => current.emails.push(value),
                _ => {}
            }
        }
    }
    if let Some((_, last)) = contact { flush(last, &mut emit); }
    Ok(())
}

fn encode(db: &Connection, selection: &Selection, format: &ContactsExportFormat)
    -> Result<(Zeroizing<String>, usize), content::Error>
{
    let mut output = Zeroizing::new(match format {
        ContactsExportFormat::Vcard => String::new(),
        ContactsExportFormat::Csv => String::from("Name,Organization,Phone,Email\r\n"),
    });
    let mut count = 0;
    visit(db, |row| {
        let selected = match selection {
            Selection::Ids(ids) => ids.contains(&row.id),
            Selection::Search(query) => query.matches(&row),
        };
        if !selected { return; }
        match format {
            ContactsExportFormat::Vcard => append_vcard(&mut output, &row),
            ContactsExportFormat::Csv => append_csv(&mut output, &row),
        }
        count += 1;
    })?;
    if count == 0 || matches!(selection, Selection::Ids(ids) if ids.len() != count) {
        return Err(content::Error::InvalidSelection);
    }
    Ok((output, count))
}

fn vcard_line(output: &mut String, line: &str) {
    let mut len = 0;
    for ch in line.chars() {
        if len + ch.len_utf8() > 75 { output.push_str("\r\n "); len = 1; }
        output.push(ch);
        len += ch.len_utf8();
    }
    output.push_str("\r\n");
}

fn append_vcard(output: &mut String, item: &Contact) {
    let escape = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,");
    let display = [&item.name, &item.organization].into_iter().chain(&item.phones).chain(&item.emails)
        .find(|value| !value.is_empty()).map(String::as_str).unwrap_or_default();
    output.push_str("BEGIN:VCARD\r\nVERSION:3.0\r\n");
    vcard_line(output, &format!("FN:{}", escape(display)));
    vcard_line(output, &format!("N:{};{};;;", escape(&item.last), escape(&item.first)));
    if !item.organization.is_empty() { vcard_line(output, &format!("ORG:{}", escape(&item.organization))); }
    for value in &item.phones { vcard_line(output, &format!("TEL:{}", escape(value))); }
    for value in &item.emails { vcard_line(output, &format!("EMAIL;TYPE=INTERNET:{}", escape(value))); }
    output.push_str("END:VCARD\r\n");
}

fn csv_cell(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{value}") } else { value.to_owned() };
    if safe.contains([',', '"', '\n', '\r']) { format!("\"{}\"", safe.replace('"', "\"\"")) } else { safe }
}

fn append_csv(output: &mut String, item: &Contact) {
    let values = [&item.name, &item.organization, &item.phones.join("\n"), &item.emails.join("\n")];
    output.push_str(&values.into_iter().map(|v| csv_cell(v)).collect::<Vec<_>>().join(","));
    output.push_str("\r\n");
}

pub(crate) fn create_fixtures(data: &Path) -> io::Result<()> {
    let root = data.join(super::external::AUDIT_DIRECTORY);
    for (folder, shape) in [("Synthetic-Contacts", "names"), ("Synthetic-Contacts-Empty", "empty"),
        ("Synthetic-Contacts-Unsupported", "unsupported")]
    {
        let path = root.join(folder);
        if path.exists() { continue; }
        storage::create_fixture(&path, "00000000-0000000000000002", BackupInspection::Verified, LOGICAL_PATHS[0])?;
        let database = path.join("00").join(format!("{:040x}", 1));
        fs::remove_file(&database)?;
        // Use a short fixture pathname while SQLite writes its journal. The final file
        // is the normal 40-character name used by the synthetic Manifest.db.
        let intermediate = root.join(format!("{folder}.db"));
        let connection = Connection::open(&intermediate).map_err(io::Error::other)?;
        let schema = if shape == "unsupported" { "CREATE TABLE Other (Value TEXT);" }
            else { "CREATE TABLE ABPerson (First TEXT, Last TEXT, Organization TEXT);" };
        connection.execute_batch(schema).map_err(io::Error::other)?;
        if shape == "names" {
            for (first, last, org) in [
                ("Synthetic", "Orchid", "Example Studio"),
                ("Synthetic", "Cedar", ""),
                ("", "", "Synthetic Library"),
            ] {
                connection.execute("INSERT INTO ABPerson VALUES (?1, ?2, ?3)", [first, last, org])
                    .map_err(io::Error::other)?;
            }
        }
        drop(connection);
        fs::rename(intermediate, database)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_selected_plain_snapshot_without_writing() {
        let work = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".work");
        fs::create_dir_all(&work).unwrap();
        let scratch = tempfile::tempdir_in(work).unwrap();
        super::super::external::create_fixtures(scratch.path()).unwrap();
        create_fixtures(scratch.path()).unwrap();
        let archive = Destination::open(&scratch.path().join("synthetic-backup-folders/Synthetic-Contacts")).unwrap();
        let (db, payload) = content::open_readonly_sqlite(&archive, DOMAIN, LOGICAL_PATHS[0], MAX_BYTES).unwrap();
        let before = fs::read(&payload.path).unwrap();
        let page = read_page(&db, &Search::new("").unwrap(), 0).unwrap();
        assert_eq!(page.total, 3);
        assert_eq!(page.entries[0].name, "Synthetic Orchid");
        assert_eq!(fs::read(&payload.path).unwrap(), before);
    }

    #[test]
    fn preserves_all_values_across_pages_and_exports_the_same_contacts() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE ABPerson (First TEXT, Last TEXT, Organization TEXT);
            CREATE TABLE ABMultiValue (UID INTEGER PRIMARY KEY, record_id INTEGER, property INTEGER, value TEXT);
            WITH RECURSIVE nums(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM nums WHERE n<51)
            INSERT INTO ABPerson SELECT 'Contact ' || n, '', 'Studio' FROM nums;
            INSERT INTO ABPerson VALUES ('','','');
            INSERT INTO ABMultiValue VALUES (1,1,3,'+1 (202) 555-0101'),(2,1,3,'+1 (202) 555-0102'),
                (3,1,4,'one@example.invalid'),(4,1,4,'two@example.invalid'),
                (5,51,4,'last@example.invalid'),(6,52,3,'12345'),(7,52,4,'   ');").unwrap();
        let all = Search::new("").unwrap();
        let first = read_page(&db, &all, 0).unwrap();
        let next = read_page(&db, &all, 1).unwrap();
        assert_eq!((first.entries.len(), next.entries.len(), next.total), (50, 2, 52));
        assert_eq!(first.entries[0].phones.len(), 2);
        assert_eq!(first.entries[0].emails.len(), 2);
        assert_eq!(next.entries[1].phones, ["12345"]);
        for query in ["2025550102", "TWO@EXAMPLE.INVALID", "contact 51"] {
            assert_eq!(read_page(&db, &Search::new(query).unwrap(), 0).unwrap().total, 1);
        }
        let selected = Selection::Ids(["1".into(), "51".into()].into_iter().collect());
        let (vcard, count) = encode(&db, &selected, &ContactsExportFormat::Vcard).unwrap();
        assert_eq!(count, 2);
        for value in ["TEL:+1 (202) 555-0102", "EMAIL;TYPE=INTERNET:two@example.invalid", "last@example.invalid"] {
            assert!(vcard.contains(value));
        }
        let (csv, count) = encode(&db, &Selection::Search(all), &ContactsExportFormat::Csv).unwrap();
        assert_eq!(count, 52);
        assert!(csv.contains("one@example.invalid\ntwo@example.invalid"));
        assert!(csv.contains("\"'+1 (202) 555-0101\n+1 (202) 555-0102\""));
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

use std::{io::Cursor, time::Duration};

use plist::{Dictionary, Value, stream::{Event, Reader}};
use serde::Serialize;
use tauri::State;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::{sleep, timeout},
};
use zeroize::Zeroizing;

use crate::{Desktop, backup::BackupError, installed_apps::{self, InstalledApp}, usb::{self, DeviceLink, LinkError}};

const SERVICE: &str = "com.apple.springboardservices";
const FRAME_BYTES: usize = 2 * 1024 * 1024;
const MAX_EVENTS: usize = 24_000;
const MAX_EXPANDED_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 12;
const METADATA_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    Device(BackupError),
    Prohibited,
    Unsupported,
    InvalidLayout,
}

impl From<BackupError> for ReadError {
    fn from(error: BackupError) -> Self { Self::Device(error) }
}

impl From<LinkError> for ReadError {
    fn from(error: LinkError) -> Self {
        match error {
            LinkError::ServiceProhibited => Self::Prohibited,
            LinkError::InvalidService => Self::Unsupported,
            _ => Self::Device(error.into()),
        }
    }
}

impl Serialize for ReadError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Device(error) => error.serialize(serializer),
            Self::Prohibited => serializer.serialize_str("layout_prohibited"),
            Self::Unsupported => serializer.serialize_str("layout_unsupported"),
            Self::InvalidLayout => serializer.serialize_str("layout_invalid"),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
enum Icon {
    Empty,
    App { bundle_id: String, name: Option<String> },
    Folder { name: Option<String>, pages: Vec<Vec<Icon>> },
    Unknown { name: Option<String>, display_identifier: Option<String> },
}

#[derive(Serialize)]
pub(crate) struct HomeScreen {
    dock: Vec<Icon>,
    pages: Vec<Vec<Icon>>,
    apps: Option<Vec<InstalledApp>>,
}

#[tauri::command]
pub(crate) async fn read_home_screen_layout(
    desktop: State<'_, Desktop>, device_id: String,
) -> Result<HomeScreen, ReadError> {
    timeout(Duration::from_secs(12), async {
        if desktop.workflow_audit == Some("apps") {
            let mut stream = open_fixture(&device_id)?;
            let mut layout = read_layout(&mut stream).await?;
            let metadata = async {
                let mut stream = installed_apps::open_fixture(&device_id)?;
                installed_apps::read_apps(&mut stream).await
            };
            layout.apps = optional_apps(metadata).await?;
            return Ok(layout);
        }
        if desktop.photo_preview { return Err(BackupError::OperationUnavailable.into()); }
        let _access = desktop.devices.lock_scan().await;
        let mut session = installed_apps::open_trusted_session(&desktop, &device_id).await?;
        let mut stream = session.service(SERVICE).await?;
        let mut layout = read_layout(&mut stream).await?;
        drop(stream);
        let metadata = async {
            let mut stream = session.service(installed_apps::SERVICE).await?;
            installed_apps::read_apps(&mut stream).await
        };
        let apps = optional_apps(metadata).await;
        let _ = timeout(Duration::from_millis(250), session.close()).await;
        layout.apps = apps?;
        Ok(layout)
    }).await.map_err(|_| BackupError::BackendUnavailable)?
}

async fn optional_apps(
    read: impl Future<Output = Result<Vec<InstalledApp>, BackupError>>,
) -> Result<Option<Vec<InstalledApp>>, BackupError> {
    match timeout(METADATA_TIMEOUT, read).await {
        Ok(Ok(apps)) => Ok(Some(apps)),
        Ok(Err(error @ (BackupError::DeviceDisconnected | BackupError::DeviceLocked | BackupError::TrustRequired))) => Err(error),
        _ => Ok(None),
    }
}

fn request() -> Value {
    dict([("command", "getIconState".into()), ("formatVersion", "2".into())])
}

async fn read_layout(stream: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> Result<HomeScreen, ReadError> {
    write_frame(stream, &request()).await?;
    parse_layout(read_frame(stream).await?)
}

async fn write_frame(stream: &mut (impl AsyncWrite + Unpin), value: &Value) -> Result<(), LinkError> {
    let mut body = Vec::new();
    value.to_writer_binary(&mut body).map_err(|_| LinkError::InvalidResponse)?;
    stream.write_u32(body.len() as u32).await?;
    stream.write_all(&body).await?;
    stream.flush().await?;
    Ok(())
}

async fn read_frame(stream: &mut (impl AsyncRead + Unpin)) -> Result<Value, ReadError> {
    let length = stream.read_u32().await.map_err(LinkError::from)? as usize;
    if !(1..=FRAME_BYTES).contains(&length) {
        return Err(ReadError::InvalidLayout);
    }
    let mut body = Zeroizing::new(vec![0; length]);
    stream.read_exact(&mut body).await.map_err(LinkError::from)?;
    decode(&body)
}

fn decode(body: &[u8]) -> Result<Value, ReadError> {
    // Binary plists can share references. Bound the expanded event stream before building a Value.
    let mut reader = Reader::new(Cursor::new(body)).enumerate();
    let (mut depth, mut expanded) = (0usize, 0usize);
    let mut over_budget = false;
    let value = Value::from_events(reader.by_ref().map_while(|(index, event)| {
        match &event {
            Ok(Event::StartArray(_) | Event::StartDictionary(_)) => depth += 1,
            Ok(Event::EndCollection) => depth = depth.saturating_sub(1),
            Ok(Event::String(text)) => expanded += text.len(),
            Ok(Event::Data(data)) => expanded += data.len(),
            _ => {}
        }
        over_budget = index >= MAX_EVENTS || depth > MAX_DEPTH || expanded > MAX_EXPANDED_BYTES;
        (!over_budget).then_some(event)
    })).map_err(|_| ReadError::InvalidLayout)?;
    if over_budget || depth != 0 || reader.next().is_some() {
        return Err(ReadError::InvalidLayout);
    }
    Ok(value)
}

fn parse_layout(value: Value) -> Result<HomeScreen, ReadError> {
    if let Some(error) = value.as_dictionary().and_then(|value| value.get("Error")).and_then(Value::as_string) {
        return Err(match error {
            "ServiceProhibited" | "PermissionDenied" => ReadError::Prohibited,
            "InvalidService" | "UnsupportedFormat" => ReadError::Unsupported,
            "DeviceLocked" | "PasswordProtected" => BackupError::DeviceLocked.into(),
            _ => ReadError::InvalidLayout,
        });
    }
    let lists = value.as_array().ok_or(ReadError::InvalidLayout)?;
    let (dock, pages) = lists.split_first().ok_or(ReadError::InvalidLayout)?;
    Ok(HomeScreen {
        dock: parse_page(dock, true)?,
        pages: pages.iter().map(|page| parse_page(page, true)).collect::<Result<_, _>>()?,
        apps: None,
    })
}

fn parse_page(value: &Value, folders: bool) -> Result<Vec<Icon>, ReadError> {
    value.as_array().ok_or(ReadError::InvalidLayout)?
        .iter().map(|entry| parse_icon(entry, folders)).collect()
}

fn parse_icon(value: &Value, folders: bool) -> Result<Icon, ReadError> {
    if value.as_boolean() == Some(false) {
        return Ok(Icon::Empty);
    }
    let entry = value.as_dictionary();
    let label = |key| entry.and_then(|entry| entry.get(key)).and_then(Value::as_string);
    let name = label("displayName").and_then(safe_text);
    let display_identifier = label("displayIdentifier").and_then(safe_id);
    if label("listType") == Some("folder") && folders {
        let pages = entry.and_then(|entry| entry.get("iconLists")).and_then(Value::as_array)
            .ok_or(ReadError::InvalidLayout)?
            .iter().map(|page| parse_page(page, false)).collect::<Result<_, _>>()?;
        return Ok(Icon::Folder { name, pages });
    }
    let non_app = label("iconType") == Some("custom")
        || entry.is_some_and(|entry| entry.contains_key("webClipURL"))
        || label("listType").is_some();
    if let Some(bundle_id) = label("bundleIdentifier").filter(|_| !non_app).and_then(safe_id) {
        return Ok(Icon::App { bundle_id, name });
    }
    Ok(Icon::Unknown { name, display_identifier })
}

fn safe_text(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 512 && !text.chars().any(char::is_control)).then(|| text.to_owned())
}

fn safe_id(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= 255 && text.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))).then(|| text.to_owned())
}

fn dict<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Dictionary(fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

fn open_fixture(device: &str) -> Result<DeviceLink, ReadError> {
    let mut wait = Duration::ZERO;
    let response = match device {
        "fixture-app-a" => {
            wait = Duration::from_millis(450);
            sample_layout()
        }
        "fixture-app-b" => Value::Array(vec![Value::Array(vec![]), Value::Array(vec![
            dict([("bundleIdentifier", "org.example.synthetic.clock".into())]),
        ])]),
        "fixture-app-layout-only" => Value::Array(vec![Value::Array(vec![
            dict([
                ("bundleIdentifier", "org.example.synthetic.unlisted".into()),
                ("displayName", "Synthetic Standalone".into()),
            ]),
        ])]),
        "fixture-app-error" => {
            let reply = Dictionary::from_iter([("Error", Value::from("ServiceProhibited"))]);
            usb::validate_lockdown_reply("StartService", reply)?;
            return Err(ReadError::InvalidLayout);
        }
        "fixture-app-trust" => return Err(BackupError::TrustRequired.into()),
        "fixture-app-offline" => return Err(BackupError::DeviceDisconnected.into()),
        _ => return Err(BackupError::DeviceNotFound.into()),
    };
    let (client, mut peer) = tokio::io::duplex(8192);
    tokio::spawn(async move {
        if read_frame(&mut peer).await.is_ok_and(|received| received == request()) {
            sleep(wait).await;
            let _ = write_frame(&mut peer, &response).await;
        }
    });
    Ok(Box::new(client))
}

fn sample_layout() -> Value {
    let atlas = || dict([
        ("displayIdentifier", "synthetic-atlas-icon".into()),
        ("bundleIdentifier", "org.example.synthetic.atlas".into()),
        ("displayName", "Synthetic Atlas Icon".into()),
    ]);
    let notes = dict([("bundleIdentifier", "org.example.synthetic.notes".into())]);
    let folder = dict([
        ("listType", "folder".into()),
        ("displayName", "Synthetic Folder".into()),
        ("iconLists", Value::Array(vec![
            Value::Array(vec![atlas(), false.into(), notes]),
            Value::Array(vec![
                dict([("displayIdentifier", "synthetic-unknown-entry".into())]),
                dict([
                    ("bundleIdentifier", "org.example.synthetic.unlisted".into()),
                    ("displayName", "Synthetic Unlisted".into()),
                ]),
            ]),
        ])),
    ]);
    Value::Array(vec![
        Value::Array(vec![atlas(), false.into(), dict([("iconType", "custom".into())])]),
        Value::Array(vec![false.into(), folder, atlas()]),
        Value::Array(vec![atlas()]),
        Value::Array(vec![]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preserves_order_slots_folder_pages_and_duplicate_identifiers() {
        let mut stream = open_fixture("fixture-app-a").ok().unwrap();
        let view = read_layout(&mut stream).await.unwrap();
        assert_eq!(view.pages.len(), 3);
        assert!(view.pages[2].is_empty());
        assert_eq!(view.dock[1], Icon::Empty);
        assert_eq!(view.pages[0][0], Icon::Empty);
        assert_eq!(view.dock[0], view.pages[0][2]);
        assert_eq!(view.dock[0], view.pages[1][0]);
        let Icon::Folder { name, pages } = &view.pages[0][1] else { panic!("expected folder") };
        assert_eq!(name.as_deref(), Some("Synthetic Folder"));
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0][1], Icon::Empty);
        assert_eq!(pages[0][0], view.dock[0]);
        assert!(matches!(&pages[1][0], Icon::Unknown { display_identifier: Some(id), .. } if id == "synthetic-unknown-entry"));
    }

    #[tokio::test]
    async fn distinguishes_permission_unavailable_and_disconnect() {
        assert!(matches!(open_fixture("fixture-app-error"), Err(ReadError::Prohibited)));
        assert!(matches!(open_fixture("fixture-app-trust"), Err(ReadError::Device(BackupError::TrustRequired))));
        let invalid = Dictionary::from_iter([("Error", Value::from("InvalidService"))]);
        assert_eq!(usb::validate_lockdown_reply("StartService", invalid).map_err(ReadError::from),
                   Err(ReadError::Unsupported));
        let (mut client, mut peer) = tokio::io::duplex(2048);
        tokio::spawn(async move { assert_eq!(read_frame(&mut peer).await.unwrap(), request()); });
        assert!(matches!(read_layout(&mut client).await, Err(ReadError::Device(BackupError::DeviceDisconnected))));
    }

    #[test]
    fn rejects_invalid_and_over_budget_plists() {
        assert!(parse_layout(Value::Array(vec![])).is_err());
        assert!(parse_layout(Value::Array(vec![true.into()])).is_err());
        let wrap = |value| Value::Array(vec![value]);
        let deep = (0..=MAX_DEPTH).fold(false.into(), |value, _| wrap(value));
        let repeated = Value::Array(vec![Value::String("x".repeat(8192)); 600]);
        for value in [deep, repeated, Value::Array(vec![false.into(); MAX_EVENTS])] {
            let mut bytes = Vec::new();
            value.to_writer_binary(&mut bytes).unwrap();
            assert!(bytes.len() < FRAME_BYTES);
            assert_eq!(decode(&bytes), Err(ReadError::InvalidLayout));
        }
    }
}

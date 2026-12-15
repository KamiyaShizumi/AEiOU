// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::BTreeMap, time::Duration};

use plist::{Dictionary, Value};
use serde::Serialize;
use tauri::State;
use tokio::{io::{AsyncRead, AsyncWrite}, time::{sleep, timeout}};

use crate::{Desktop, backup::BackupError, usb::{DeviceLink, LinkError, Lockdown, UsbMux, receive_plist, send_plist}};

pub(crate) const SERVICE: &str = "com.apple.mobile.installation_proxy";
const ATTRIBUTES: [&str; 5] = [
    "CFBundleIdentifier", "CFBundleDisplayName", "CFBundleName", "CFBundleShortVersionString", "CFBundleVersion",
];
const RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const RESPONSE_FRAMES: usize = 128;
const MAX_APPS: usize = 2_000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InstalledApp {
    bundle_id: String,
    name: Option<String>,
    version: Option<String>,
}

#[tauri::command]
pub(crate) async fn list_device_apps(
    desktop: State<'_, Desktop>, device_id: String,
) -> Result<Vec<InstalledApp>, BackupError> {
    timeout(Duration::from_secs(10), async {
        if desktop.workflow_audit == Some("apps") {
            let mut stream = open_fixture(&device_id)?;
            return read_apps(&mut stream).await;
        }
        if desktop.photo_preview { return Err(BackupError::OperationUnavailable); }
        let _access = desktop.devices.lock_scan().await;
        let mut session = open_trusted_session(&desktop, &device_id).await?;
        let mut stream = session.service(SERVICE).await?;
        let _ = timeout(Duration::from_millis(250), session.close()).await;
        read_apps(&mut stream).await
    }).await.map_err(|_| BackupError::BackendUnavailable)?
}

// Callers hold the device scan lock until their service operations finish.
pub(crate) async fn open_trusted_session(desktop: &Desktop, device_id: &str) -> Result<Lockdown, BackupError> {
    let selected = desktop.devices.details_target(device_id)?;
    if desktop.backups.active_device().as_ref().is_some_and(|id| id.eq_ignore_ascii_case(&selected.udid)) {
        return Err(BackupError::TaskInProgress);
    }
    let mux = UsbMux::default();
    let device = mux.devices().await?.into_iter()
        .find(|target| target.udid.eq_ignore_ascii_case(&selected.udid)).ok_or(LinkError::Disconnected)?;
    Ok(mux.lockdown(&device).await?)
}

fn browse_request() -> Dictionary {
    let options = dict([
        ("ApplicationType", "User".into()),
        ("ReturnAttributes", Value::Array(ATTRIBUTES.into_iter().map(Value::from).collect())),
    ]);
    dict([("Command", "Browse".into()), ("ClientOptions", Value::Dictionary(options))])
}

pub(crate) async fn read_apps(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
) -> Result<Vec<InstalledApp>, BackupError> {
    send_plist(stream, &browse_request()).await?;
    let mut budget = RESPONSE_BYTES;
    let mut records = 0;
    let mut apps = BTreeMap::new();
    for _ in 0..RESPONSE_FRAMES {
        let mut response = receive_plist(stream, &mut budget).await?;
        if response.contains_key("Error") { return Err(BackupError::OperationUnavailable); }
        let complete = match response.get("Status").and_then(Value::as_string) {
            Some("Complete") => true,
            Some("BrowsingApplications") => false,
            _ => return Err(BackupError::BackendUnavailable),
        };
        if let Some(batch) = response.remove("CurrentList") {
            let batch = batch.into_array().ok_or(BackupError::BackendUnavailable)?;
            records += batch.len();
            if records > MAX_APPS { return Err(BackupError::BackendUnavailable); }
            for item in batch {
                let entry = item.as_dictionary().ok_or(BackupError::BackendUnavailable)?;
                if let Some(app) = summarize(entry) {
                    apps.entry(app.bundle_id.to_ascii_lowercase()).or_insert(app);
                }
            }
        }
        if complete { return Ok(apps.into_values().collect()); }
    }
    Err(BackupError::BackendUnavailable)
}

fn summarize(entry: &Dictionary) -> Option<InstalledApp> {
    let bundle_id = entry.get("CFBundleIdentifier")?.as_string()?.trim();
    if bundle_id.is_empty() || bundle_id.len() > 255
        || !bundle_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return None;
    }
    let text = |key| entry.get(key).and_then(Value::as_string).map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control))
        .map(str::to_owned);
    Some(InstalledApp {
        bundle_id: bundle_id.into(),
        name: text("CFBundleDisplayName").or_else(|| text("CFBundleName")),
        version: text("CFBundleShortVersionString").or_else(|| text("CFBundleVersion")),
    })
}

fn dict<const N: usize>(fields: [(&str, Value); N]) -> Dictionary {
    fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

pub(crate) fn open_fixture(device: &str) -> Result<DeviceLink, BackupError> {
    let rows = match device {
        "fixture-app-a" => Some((
            vec![
                Value::Dictionary(dict([
                    ("CFBundleIdentifier", "org.example.synthetic.atlas".into()),
                    ("CFBundleDisplayName", "Synthetic Atlas".into()),
                    ("CFBundleShortVersionString", "1.2.3".into()),
                    ("Path", "synthetic-field-not-for-display".into()),
                ])),
                Value::Dictionary(dict([
                    ("CFBundleIdentifier", "org.example.synthetic.notes".into()),
                    ("CFBundleName", "Synthetic Notes".into()),
                ])),
            ],
            Duration::from_millis(700),
        )),
        "fixture-app-b" => Some((
            vec![Value::Dictionary(dict([
                ("CFBundleIdentifier", "org.example.synthetic.clock".into()),
                ("CFBundleDisplayName", "Synthetic Clock".into()),
                ("CFBundleVersion", "42".into()),
            ]))],
            Duration::ZERO,
        )),
        "fixture-app-error" => None,
        "fixture-app-trust" => return Err(BackupError::TrustRequired),
        "fixture-app-offline" => return Err(BackupError::DeviceDisconnected),
        _ => return Err(BackupError::DeviceNotFound),
    };
    let (client, mut peer) = tokio::io::duplex(8192);
    tokio::spawn(async move {
        let incoming = receive_plist(&mut peer, &mut 8192).await;
        if !incoming.is_ok_and(|request| request == browse_request()) { return; }
        if let Some((items, wait)) = rows {
            sleep(wait).await;
            let data = dict([("Status", "BrowsingApplications".into()), ("CurrentList", Value::Array(items))]);
            if send_plist(&mut peer, &data).await.is_ok() {
                let _ = send_plist(&mut peer, &dict([("Status", "Complete".into())])).await;
            }
        } else {
            let _ = send_plist(&mut peer, &dict([("Error", "ServiceUnavailable".into())])).await;
        }
    });
    Ok(Box::new(client))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lists_only_the_requested_fields_and_preserves_missing_versions() {
        let request = browse_request();
        assert_eq!(request["Command"].as_string(), Some("Browse"));
        let options = request["ClientOptions"].as_dictionary().unwrap();
        assert_eq!(options["ApplicationType"].as_string(), Some("User"));
        let attributes: Vec<_> = options["ReturnAttributes"].as_array().unwrap()
            .iter().map(|attribute| attribute.as_string().unwrap()).collect();
        assert_eq!(attributes, ["CFBundleIdentifier", "CFBundleDisplayName", "CFBundleName",
            "CFBundleShortVersionString", "CFBundleVersion"]);
        let mut client = open_fixture("fixture-app-a").ok().unwrap();
        let apps = read_apps(&mut client).await.ok().unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].version.as_deref(), Some("1.2.3"));
        assert_eq!(apps[1].name.as_deref(), Some("Synthetic Notes"));
        assert_eq!(apps[1].version, None);
        assert!(!serde_json::to_string(&apps).unwrap().contains("synthetic-field-not-for-display"));
        let mut refused = open_fixture("fixture-app-error").ok().unwrap();
        assert!(matches!(read_apps(&mut refused).await, Err(BackupError::OperationUnavailable)));
    }

    #[tokio::test]
    async fn refuses_a_disconnect_before_completion() {
        let (mut client, mut peer) = tokio::io::duplex(8192);
        tokio::spawn(async move {
            assert_eq!(receive_plist(&mut peer, &mut 8192).await.unwrap(), browse_request());
            send_plist(&mut peer, &dict([("Status", "BrowsingApplications".into())])).await.unwrap();
        });
        assert!(matches!(read_apps(&mut client).await, Err(BackupError::DeviceDisconnected)));
    }
}

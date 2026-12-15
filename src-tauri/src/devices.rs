// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tokio::task::JoinSet;

use crate::backup::{BackupError, BackupMode, BackupStore};
use crate::device_details::identifier;
use crate::usb::{DISCOVERY_TIMEOUT, LinkError, UsbDevice, UsbMux};

const MEASUREMENTS: [&str; 6] = [
    "battery_level_percent", "battery_net_power_w", "usb_port_output_power_w",
    "usb_device_input_power_w", "usb_pd_negotiated_limit_w", "usb_link_speed_mbps",
];
const BATTERY_LEVEL_SOURCE: &str = "Lockdown / com.apple.mobile.battery / BatteryCurrentCapacity";

#[derive(Clone, Serialize)]
struct Measurement {
    kind: &'static str,
    status: &'static str,
    value: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceView {
    pub id: String,
    pub model: Option<String>,
    os_version: Option<String>,
    serial_number: Option<String>,
    connection: &'static str,
    trust: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    connection_issue: Option<&'static str>,
    measurements: Vec<Measurement>,
    backup_modes: Vec<BackupMode>,
}

impl DeviceView {
    pub(crate) fn link_fixtures() -> Vec<Self> {
        [
            ("fixture-link-usb2", "Synthetic USB 2", "connected"),
            ("fixture-link-super", "Synthetic SuperSpeed", "connected"),
            ("fixture-link-unknown", "Synthetic Link Unknown", "connected"),
            ("fixture-link-disconnected", "Synthetic Link Offline", "disconnected"),
        ].into_iter().map(|(id, model, connection)| Self {
            id: id.into(), model: Some(model.into()), connection, ..Self::media_fixture()
        }).collect()
    }

    pub(crate) fn file_fixtures() -> Vec<Self> {
        [
            ("fixture-files-a", "Synthetic Files A", "connected", "trusted"),
            ("fixture-files-b", "Synthetic Files B", "connected", "trusted"),
            ("fixture-files-trust", "Synthetic Files Needs Trust", "connected", "trust_required"),
        ].into_iter().map(|(id, model, connection, trust)| Self {
            id: id.into(), model: Some(model.into()), connection, trust, ..Self::media_fixture()
        }).collect()
    }

    pub(crate) fn application_fixtures() -> Vec<Self> {
        [
            ("fixture-app-a", "Synthetic Apps A", "connected", "trusted"),
            ("fixture-app-b", "Synthetic Apps B", "connected", "trusted"),
            ("fixture-app-trust", "Synthetic App Needs Trust", "connected", "trust_required"),
            ("fixture-app-offline", "Synthetic App Offline", "disconnected", "trusted"),
            ("fixture-app-error", "Synthetic App Failure", "connected", "trusted"),
            ("fixture-app-layout-only", "Synthetic Layout Only", "connected", "trusted"),
        ].into_iter().map(|(id, model, connection, trust)| Self {
            id: id.into(), model: Some(model.into()), connection, trust, ..Self::media_fixture()
        }).collect()
    }

    pub(crate) fn connection_fixtures() -> Vec<Self> {
        [
            ("Synthetic Trusted", "connected", "trusted", None),
            ("Synthetic Needs Trust", "connected", "trust_required", None),
            ("Synthetic Locked", "connected", "locked", None),
            ("Synthetic Unknown", "connected", "unknown", Some("invalid_response")),
            ("Synthetic Disconnected", "disconnected", "trusted", None),
        ].into_iter().enumerate().map(|(index, (model, connection, trust, connection_issue))| {
            Self {
                id: format!("fixture-connection-{index}"), model: Some(model.into()),
                serial_number: (trust == "trusted" && connection == "connected").then(|| "SYNTHETIC-CONNECTION-SERIAL".into()),
                connection, trust, connection_issue, ..Self::media_fixture()
            }
        }).collect()
    }

    pub(crate) fn battery_fixture(id: &str, model: &str, charge: Option<u8>) -> Self {
        Self { id: id.into(), model: Some(model.into()), measurements: measurements(charge, "Simulated"), ..Self::media_fixture() }
    }

    pub(crate) fn media_fixture() -> Self {
        Self {
            id: crate::media_fixture::DEVICE_ID.to_owned(), model: Some("Synthetic iPhone".to_owned()),
            os_version: None, serial_number: None, connection: "connected", trust: "trusted", connection_issue: None,
            measurements: Vec::new(), backup_modes: Vec::new(),
        }
    }
}

struct Tracked {
    target: UsbDevice,
    view: DeviceView,
    encrypted: Option<bool>,
}

#[derive(Default)]
struct Registry {
    devices: BTreeMap<String, Tracked>,
    next_id: u64,
}

#[derive(Default)]
pub(crate) struct Devices {
    registry: Mutex<Registry>,
    scan: tokio::sync::Mutex<()>,
}

struct Readings {
    model: Option<String>,
    version: Option<String>,
    serial_number: Option<String>,
    battery: Option<u8>,
    will_encrypt: Option<bool>,
}

impl Devices {
    pub(crate) async fn refresh(&self, service: &'static str, backups: &BackupStore) -> &'static str {
        let _scan = self.scan.lock().await;
        if service != "running" {
            self.disconnected();
            return "service_unavailable";
        }
        let mux = UsbMux::default();
        let Ok(Ok(current)) = tokio::time::timeout(DISCOVERY_TIMEOUT, mux.devices()).await else {
            self.disconnected();
            return "unavailable";
        };
        let active = backups.active_device();
        let mut seen = HashSet::new();
        let mut probes = JoinSet::new();
        for target in current {
            let key = target.udid.to_ascii_lowercase();
            seen.insert(key.clone());
            if active.as_ref().is_some_and(|id| id.eq_ignore_ascii_case(&key)) {
                continue;
            }
            probes.spawn(async move {
                let readings = tokio::time::timeout(DISCOVERY_TIMEOUT, probe(mux, &target))
                    .await.unwrap_or(Err(LinkError::Unavailable));
                (key, target, readings)
            });
        }
        let mut readings = Vec::new();
        while let Some(result) = probes.join_next().await {
            if let Ok(result) = result { readings.push(result); }
        }
        let mut registry = self.registry.lock().unwrap();
        for (key, tracked) in &mut registry.devices {
            if !seen.contains(key) { mark_disconnected(&mut tracked.view); }
        }
        readings.sort_by(|a, b| a.0.cmp(&b.0));
        for (key, target, result) in readings {
            let previous = registry.devices.remove(&key);
            let mut view = if let Some(previous) = previous {
                previous.view
            } else {
                registry.next_id += 1;
                DeviceView {
                    id: format!("USB {}", registry.next_id), model: None, os_version: None, serial_number: None,
                    connection: "connected", trust: "unknown", connection_issue: None,
                    measurements: measurements(None, BATTERY_LEVEL_SOURCE),
                    backup_modes: Vec::new(),
                }
            };
            view.connection = "connected";
            view.connection_issue = None;
            let mut encrypted = None;
            match result {
                Ok(readings) => {
                    view.trust = "trusted";
                    view.model = readings.model;
                    view.os_version = readings.version;
                    view.serial_number = readings.serial_number.or(view.serial_number);
                    view.measurements = measurements(readings.battery, BATTERY_LEVEL_SOURCE);
                    encrypted = readings.will_encrypt;
                }
                Err(error) => {
                    view.connection_issue = match error {
                        LinkError::InvalidResponse => Some("invalid_response"),
                        LinkError::Unavailable => Some("unavailable"),
                        _ => None,
                    };
                    view.trust = match error {
                        LinkError::TrustRequired => "trust_required",
                        LinkError::Locked => "locked",
                        _ => "unknown",
                    };
                    view.model = None;
                    view.os_version = None;
                    view.serial_number = None;
                    view.measurements = measurements(None, BATTERY_LEVEL_SOURCE);
                    if matches!(error, LinkError::Disconnected) { mark_disconnected(&mut view); }
                }
            }
            registry.devices.insert(key, Tracked { target, view, encrypted });
        }
        if registry.devices.len() > 64 {
            registry.devices.retain(|key, _| seen.contains(key));
        }
        "ready"
    }

    fn disconnected(&self) {
        for tracked in self.registry.lock().unwrap().devices.values_mut() {
            mark_disconnected(&mut tracked.view);
        }
    }

    pub(crate) fn views(&self, backups: &BackupStore) -> Vec<DeviceView> {
        let registry = self.registry.lock().unwrap();
        let mut devices: Vec<_> = registry.devices.values().map(|tracked| {
            let mut view = tracked.view.clone();
            view.backup_modes.clear();
            if view.connection == "connected" && view.trust == "trusted" && tracked.encrypted == Some(false) {
                view.backup_modes.push(BackupMode::Full);
                if backups.has_base(&tracked.target.udid) { view.backup_modes.push(BackupMode::Incremental); }
            }
            view
        }).collect();
        devices.sort_by_key(|view| (view.connection != "connected", view.id.clone()));
        devices
    }

    pub(crate) fn ids(&self) -> BTreeMap<String, String> {
        self.registry.lock().unwrap().devices.iter()
            .map(|(key, tracked)| (key.clone(), tracked.view.id.clone())).collect()
    }

    pub(crate) async fn lock_scan(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.scan.lock().await
    }

    pub(crate) fn try_lock_scan(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        self.scan.try_lock().ok()
    }

    fn trusted(&self, id: &str) -> Result<(UsbDevice, Option<String>, Option<bool>), BackupError> {
        let registry = self.registry.lock().unwrap();
        let tracked = registry.devices.values().find(|device| device.view.id == id)
            .ok_or(BackupError::DeviceNotFound)?;
        if tracked.view.connection == "disconnected" { return Err(BackupError::DeviceDisconnected); }
        match tracked.view.trust {
            "locked" => return Err(BackupError::DeviceLocked),
            "trust_required" => return Err(BackupError::TrustRequired),
            "trusted" => {}
            _ => return Err(BackupError::OperationUnavailable),
        }
        Ok((tracked.target.clone(), tracked.view.model.clone(), tracked.encrypted))
    }

    pub(crate) fn details_target(&self, id: &str) -> Result<UsbDevice, BackupError> {
        self.trusted(id).map(|(target, _, _)| target)
    }

    pub(crate) fn target(&self, id: &str) -> Result<(UsbDevice, Option<String>), BackupError> {
        let (target, model, encrypted) = self.trusted(id)?;
        match encrypted {
            Some(false) => Ok((target, model)),
            Some(true) => Err(BackupError::BackupEncrypted),
            None => Err(BackupError::OperationUnavailable),
        }
    }
}

async fn probe(mux: UsbMux, target: &UsbDevice) -> Result<Readings, LinkError> {
    let mut session = mux.lockdown(target).await?;
    let model = session.text("ProductType").await;
    let version = session.text("ProductVersion").await;
    let serial_number = session.text("SerialNumber").await
        .and_then(|text| identifier(&plist::Value::String(text)));
    let battery = session.battery().await;
    let will_encrypt = session.will_encrypt().await.ok().flatten();
    let _ = tokio::time::timeout(Duration::from_millis(400), session.close()).await;
    Ok(Readings { model, version, serial_number, battery, will_encrypt })
}

fn measurements(battery: Option<u8>, battery_source: &'static str) -> Vec<Measurement> {
    MEASUREMENTS.into_iter().map(|kind| {
        let value = if kind == "battery_level_percent" { battery } else { None };
        Measurement {
            kind, status: if value.is_some() { "available" } else { "unavailable" },
            value, source: value.map(|_| battery_source),
        }
    }).collect()
}

fn mark_disconnected(device: &mut DeviceView) {
    device.connection = "disconnected";
    device.serial_number = None;
    device.connection_issue = None;
    for measurement in &mut device.measurements {
        if measurement.value.is_some() { measurement.status = "stale"; }
    }
}

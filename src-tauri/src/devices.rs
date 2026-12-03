// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tokio::task::JoinSet;

use crate::backup::{BackupError, BackupMode, BackupStore};
use crate::usb::{DISCOVERY_TIMEOUT, LinkError, UsbDevice, UsbMux};

const MEASUREMENTS: [&str; 6] = [
    "battery_level_percent", "battery_net_power_w", "usb_port_output_power_w",
    "usb_device_input_power_w", "usb_pd_negotiated_limit_w", "usb_link_speed_mbps",
];

#[derive(Clone, Serialize)]
struct Measurement {
    kind: &'static str,
    status: &'static str,
    value: Option<u8>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceView {
    pub id: String,
    pub model: Option<String>,
    os_version: Option<String>,
    connection: &'static str,
    trust: &'static str,
    measurements: Vec<Measurement>,
    backup_modes: Vec<BackupMode>,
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

type Readings = (Option<String>, Option<String>, Option<u8>, Option<bool>);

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
                    id: format!("USB {}", registry.next_id), model: None, os_version: None,
                    connection: "connected", trust: "unknown", measurements: measurements(None),
                    backup_modes: Vec::new(),
                }
            };
            view.connection = "connected";
            let mut encrypted = None;
            match result {
                Ok((model, version, battery, will_encrypt)) => {
                    view.trust = "trusted";
                    view.model = model;
                    view.os_version = version;
                    view.measurements = measurements(battery);
                    encrypted = will_encrypt;
                }
                Err(error) => {
                    view.trust = match error {
                        LinkError::TrustRequired => "trust_required",
                        LinkError::Locked => "locked",
                        _ => "unknown",
                    };
                    view.model = None;
                    view.os_version = None;
                    view.measurements = measurements(None);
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

    pub(crate) fn target(&self, id: &str) -> Result<(UsbDevice, Option<String>), BackupError> {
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
        match tracked.encrypted {
            Some(false) => Ok((tracked.target.clone(), tracked.view.model.clone())),
            Some(true) => Err(BackupError::BackupEncrypted),
            None => Err(BackupError::OperationUnavailable),
        }
    }
}

async fn probe(mux: UsbMux, target: &UsbDevice) -> Result<Readings, LinkError> {
    let mut session = mux.lockdown(target).await?;
    let model = session.text("ProductType").await;
    let version = session.text("ProductVersion").await;
    let battery = session.battery().await;
    let will_encrypt = session.will_encrypt().await.ok().flatten();
    let _ = tokio::time::timeout(Duration::from_millis(400), session.close()).await;
    Ok((model, version, battery, will_encrypt))
}

fn measurements(battery: Option<u8>) -> Vec<Measurement> {
    MEASUREMENTS.into_iter().map(|kind| {
        let value = if kind == "battery_level_percent" { battery } else { None };
        Measurement { kind, status: if value.is_some() { "available" } else { "unavailable" }, value }
    }).collect()
}

fn mark_disconnected(device: &mut DeviceView) {
    device.connection = "disconnected";
    for measurement in &mut device.measurements {
        if measurement.value.is_some() { measurement.status = "stale"; }
    }
}

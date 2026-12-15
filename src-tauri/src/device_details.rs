// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use plist::{Dictionary, Value};
use serde::Serialize;
use tokio::time::timeout;

use crate::platform;
use crate::usb::{DeviceLink, LinkError, UsbDevice, UsbMux, exchange_plist};

const IO_TIMEOUT: Duration = Duration::from_millis(1100);
const BATTERY_SOURCE: &str = "IORegistry / AppleSmartBattery";
const COMPONENT_KEYS: &[(&str, &str)] = &[
    ("board_serial", "MLBSerialNumber"),
    ("battery_serial", "BatterySerialNumber"),
    ("display_serial", "PanelSerialNumber"),
    ("display_serial", "RawPanelSerialNumber"),
    ("display_serial", "ScreenSerialNumber"),
    ("cover_glass_serial", "CoverglassSerialNumber"),
    ("front_camera_serial", "FrontFacingCameraModuleSerialNumber"),
    ("rear_camera_serial", "RearFacingCameraModuleSerialNumber"),
    ("ultrawide_camera_serial", "RearFacingSuperWideCameraModuleSerialNumber"),
    ("telephoto_camera_serial", "RearFacingTelephotoCameraModuleSerialNumber"),
    ("infrared_camera_serial", "FrontFacingIRCameraModuleSerialNumber"),
    ("projector_serial", "FrontFacingIRStructuredLightProjectorModuleSerialNumber"),
    ("baseband_serial", "BasebandSerialNumber"),
];

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceDetails {
    properties: Vec<Field>,
    components: Vec<Field>,
    battery: BatteryDiagnostics,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage: Option<Storage>,
}

#[derive(Default, PartialEq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum BatteryStatus {
    Reported,
    NotReported,
    #[default]
    Unavailable,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatteryDiagnostics {
    status: BatteryStatus,
    sampled_at_unix_ms: Option<u64>,
    cycle_count: Option<u32>,
    voltage_mv: Option<u32>,
    design_capacity_mah: Option<u32>,
    full_charge_capacity_mah: Option<u32>,
    capacity_ratio_percent: Option<u32>,
    source: BatterySource,
}

#[derive(Default, Serialize)]
enum BatterySource {
    #[default]
    #[serde(rename = "IORegistry / AppleSmartBattery")]
    IoRegistry,
    Simulated,
}

impl BatteryDiagnostics {
    fn from_registry(values: &Dictionary, sampled_at_unix_ms: Option<u64>) -> Self {
        let metadata = values.get("BatteryData").and_then(Value::as_dictionary);
        let cycle_count = quantity(values, "CycleCount");
        let voltage_mv = quantity(values, "AppleRawBatteryVoltage");
        let design_capacity_mah = metadata.and_then(|data| quantity(data, "DesignCapacity")).filter(|value| *value > 0);
        let full_charge_capacity_mah = metadata.and_then(|data| quantity(data, "FullChargeCapacity")).filter(|value| *value > 0);
        let capacity_ratio_percent = full_charge_capacity_mah.zip(design_capacity_mah)
            .filter(|&(full, design)| full > 0 && design > 0)
            .map(|(full, design)| (full * 100 + design / 2) / design);
        let status = if [cycle_count, voltage_mv, design_capacity_mah, full_charge_capacity_mah]
            .into_iter().any(|reading| reading.is_some())
        {
            BatteryStatus::Reported
        } else {
            BatteryStatus::NotReported
        };
        Self { status, sampled_at_unix_ms, cycle_count, voltage_mv, design_capacity_mah,
            full_charge_capacity_mah, capacity_ratio_percent, source: BatterySource::IoRegistry }
    }
}

impl DeviceDetails {
    pub(crate) fn empty_battery_fixture() -> Self {
        let mut battery = BatteryDiagnostics::from_registry(&Dictionary::new(), None);
        battery.source = BatterySource::Simulated;
        Self { battery, ..Self::default() }
    }

    pub(crate) fn smoke_fixture() -> Self {
        let metadata: Dictionary = [("DesignCapacity", Value::from(4000_u64)), ("FullChargeCapacity", Value::from(3680_u64))]
            .into_iter().collect();
        let values: Dictionary = [("CycleCount", Value::from(0_u64)), ("BatteryData", Value::Dictionary(metadata))]
            .into_iter().collect();
        let mut battery = BatteryDiagnostics::from_registry(&values, Some(1_700_000_000_000));
        battery.source = BatterySource::Simulated;
        Self { battery, ..Self::default() }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Storage {
    total_disk_bytes: Option<u64>,
    data_capacity_bytes: Option<u64>,
    data_available_bytes: Option<u64>,
    system_capacity_bytes: Option<u64>,
    system_available_bytes: Option<u64>,
    source: &'static str,
}

fn bounded_available(available: Option<u64>, capacity: Option<u64>) -> Option<u64> {
    match (available, capacity) {
        (Some(avail), Some(cap)) if avail <= cap => Some(avail),
        (Some(_), Some(_)) => None,
        (Some(avail), None) => Some(avail),
        (None, _) => None,
    }
}

fn storage_usage(values: &Dictionary) -> Option<Storage> {
    let total_disk_bytes = values.get("TotalDiskCapacity").and_then(Value::as_unsigned_integer);
    let data_capacity_bytes = values.get("TotalDataCapacity").and_then(Value::as_unsigned_integer);
    let data_available_bytes = bounded_available(
        values.get("TotalDataAvailable").and_then(Value::as_unsigned_integer),
        data_capacity_bytes,
    );
    let system_capacity_bytes = values.get("TotalSystemCapacity").and_then(Value::as_unsigned_integer);
    let system_available_bytes = bounded_available(
        values.get("TotalSystemAvailable").and_then(Value::as_unsigned_integer),
        system_capacity_bytes,
    );
    if total_disk_bytes.is_none()
        && data_capacity_bytes.is_none()
        && data_available_bytes.is_none()
        && system_capacity_bytes.is_none()
        && system_available_bytes.is_none()
    {
        return None;
    }
    Some(Storage {
        total_disk_bytes,
        data_capacity_bytes,
        data_available_bytes,
        system_capacity_bytes,
        system_available_bytes,
        source: "Lockdown / com.apple.disk_usage",
    })
}

#[derive(Serialize)]
struct Field {
    key: &'static str,
    value: String,
    source: &'static str,
}

fn add(fields: &mut Vec<Field>, key: &'static str, value: Option<String>, source: &'static str) {
    if let Some(value) = value {
        if !fields.iter().any(|field| field.key == key) {
            fields.push(Field { key, value, source });
        }
    }
}

pub(crate) fn identifier(value: &Value) -> Option<String> {
    let text = value.as_string().or_else(|| {
        value.as_data().and_then(|bytes| std::str::from_utf8(bytes).ok())
    })?.trim_matches([' ', '\0']);
    if !(6..=32).contains(&text.len())
        || !text.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || text.bytes().all(|byte| byte == b'0' || byte == b'F' || byte == b'f')
    {
        return None;
    }
    Some(text.to_owned())
}

fn property_text(value: &Value) -> Option<String> {
    let text = value.as_string()?.trim();
    (!text.is_empty() && text.len() <= 128 && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

fn component_value(key: &str, value: &Value) -> Option<String> {
    if key == "baseband_serial" && let Some(data) = value.as_data() {
        if (2..=32).contains(&data.len()) && data.iter().any(|byte| *byte != 0 && *byte != 255) {
            return Some(data.iter().map(|byte| format!("{byte:02X}")).collect());
        }
        return None;
    }
    identifier(value)
}

fn copy_component(fields: &mut Vec<Field>, values: &Dictionary, source: &'static str) {
    for &(label, key) in COMPONENT_KEYS {
        add(fields, label, values.get(key).and_then(|value| component_value(label, value)), source);
    }
}

pub(crate) async fn read(target: &UsbDevice) -> Result<DeviceDetails, LinkError> {
    let mux = UsbMux::default();
    let mut session = timeout(Duration::from_secs(3), async {
        let device = mux.devices().await?.into_iter()
            .find(|device| device.udid.eq_ignore_ascii_case(&target.udid))
            .ok_or(LinkError::Disconnected)?;
        mux.lockdown(&device).await
    }).await.map_err(|_| LinkError::Unavailable)??;

    let mut details = DeviceDetails::default();
    let properties = timeout(IO_TIMEOUT, session.properties(None)).await
        .map_err(|_| LinkError::Unavailable)?.ok();
    if let Some(values) = &properties {
        for (label, key) in [
            ("device_name", "DeviceName"),
            ("product_type", "ProductType"),
            ("model_number", "ModelNumber"),
            ("hardware_model", "HardwareModel"),
            ("system_version", "ProductVersion"),
            ("system_build", "BuildVersion"),
            ("hardware_platform", "HardwarePlatform"),
            ("architecture", "CPUArchitecture"),
            ("sales_region", "RegionInfo"),
            ("modem_firmware", "BasebandVersion"),
        ] {
            add(&mut details.properties, label, values.get(key).and_then(property_text), "Lockdown");
        }
        add(&mut details.properties, "serial_number", values.get("SerialNumber").and_then(identifier), "Lockdown");
    }
    if !details.properties.iter().any(|field| field.key == "serial_number") {
        if let Some(value) = timeout(IO_TIMEOUT, session.text("SerialNumber")).await
            .map_err(|_| LinkError::Unavailable)?
        {
            add(&mut details.properties, "serial_number", identifier(&Value::String(value)), "Lockdown");
        }
    }
    if let Ok(Ok(disk)) = timeout(IO_TIMEOUT, session.properties(Some("com.apple.disk_usage"))).await {
        details.storage = storage_usage(&disk);
    }

    let relay = timeout(Duration::from_secs(2), async {
        match session.service("com.apple.mobile.diagnostics_relay").await {
            Ok(stream) => Ok(stream),
            Err(_) => session.service("com.apple.iosdiagnostics.relay").await,
        }
    }).await;
    let _ = timeout(Duration::from_millis(350), session.close()).await;
    if let Ok(Ok(stream)) = relay {
        Relay { stream: Some(stream) }.read_components(&mut details).await;
    }
    if let Some(values) = &properties {
        copy_component(&mut details.components, values, "Lockdown");
    }
    Ok(details)
}

struct Relay {
    stream: Option<DeviceLink>,
}

impl Relay {
    async fn request(&mut self, fields: Dictionary, payload: &str) -> Option<Dictionary> {
        let stream = self.stream.as_mut()?;
        let reply = match timeout(IO_TIMEOUT, exchange_plist(stream, &fields)).await {
            Ok(Ok(reply)) => reply,
            _ => {
                self.stream = None;
                return None;
            }
        };
        if reply.get("Status").and_then(Value::as_string) != Some("Success") {
            return None;
        }
        let values = reply.get("Diagnostics")?.as_dictionary()?.get(payload)?.as_dictionary()?;
        match values.get("Status").and_then(Value::as_string) {
            None | Some("Success") => Some(values.clone()),
            _ => None,
        }
    }

    async fn entry(&mut self, key: &str, value: &str) -> Option<Dictionary> {
        let mut request = Dictionary::new();
        request.insert("Request".into(), "IORegistry".into());
        request.insert(key.into(), value.into());
        self.request(request, "IORegistry").await
    }

    async fn read_components(&mut self, details: &mut DeviceDetails) {
        // Prefer readings tied to a named registry entry over MobileGestalt's less specific values.
        if let Some(battery) = self.entry("EntryName", "AppleSmartBattery").await {
            let sampled_at = SystemTime::now().duration_since(UNIX_EPOCH).ok()
                .and_then(|elapsed| elapsed.as_millis().try_into().ok());
            details.battery = BatteryDiagnostics::from_registry(&battery, sampled_at);
            let serial = ["Serial", "SerialNumber", "BatterySerialNumber"].iter()
                .find_map(|key| battery.get(key).and_then(identifier));
            add(&mut details.components, "battery_serial", serial, BATTERY_SOURCE);
            for (key, reading, suffix) in [
                ("battery_cycles", details.battery.cycle_count, ""),
                ("battery_voltage", details.battery.voltage_mv, " mV"),
                ("battery_design", details.battery.design_capacity_mah, " mAh"),
                ("battery_full_charge", details.battery.full_charge_capacity_mah, " mAh"),
            ] {
                add(&mut details.properties, key, reading.map(|value| format!("{value}{suffix}")), BATTERY_SOURCE);
            }
        }
        if let Some(storage) = self.entry("EntryName", "AppleANS3CGv2Controller").await {
            add(&mut details.components, "storage_controller_serial",
                storage.get("Serial Number").and_then(identifier), "IORegistry / AppleANS3CGv2Controller");
        }
        for name in ["mogul-display", "display-auth", "panel-auth"] {
            if let Some(serial) = self.entry("EntryName", name).await
                .and_then(|node| display_certificate_serial(&node))
            {
                add(&mut details.components, "display_serial", Some(serial), "IORegistry / Display certificate");
                break;
            }
        }
        if !details.components.iter().any(|field| field.key == "display_serial") {
            for key in ["EntryClass", "EntryName"] {
                if let Some(panel) = self.entry(key, "AppleCLCD2").await {
                    let raw = panel.get("Panel_ID").and_then(Value::as_string);
                    let serial = raw.and_then(|panel| panel.split('+').next()).and_then(panel_serial);
                    if serial.is_some() {
                        add(&mut details.components, "display_serial", serial, "IORegistry / AppleCLCD2 Panel_ID");
                        break;
                    }
                }
            }
        }
        let mut request = Dictionary::new();
        request.insert("Request".into(), "MobileGestalt".into());
        let keys = COMPONENT_KEYS.iter().map(|(_, key)| Value::from(*key))
            .chain(std::iter::once(Value::from("SerialNumber"))).collect();
        request.insert("MobileGestaltKeys".into(), Value::Array(keys));
        if let Some(values) = self.request(request, "MobileGestalt").await {
            add(&mut details.properties, "serial_number", values.get("SerialNumber").and_then(identifier), "MobileGestalt");
            copy_component(&mut details.components, &values, "MobileGestalt");
        }
        if !details.components.iter().any(|field| field.key == "display_serial") {
            if let Some(tree) = self.entry("CurrentPlane", "IODeviceTree").await {
                for name in display_nodes(&tree) {
                    if let Some(serial) = self.entry("EntryName", &name).await
                        .and_then(|node| display_certificate_serial(&node))
                    {
                        add(&mut details.components, "display_serial", Some(serial), "IORegistry / Display certificate");
                        break;
                    }
                }
            }
        }
    }
}

fn display_nodes(tree: &Dictionary) -> Vec<String> {
    let mut pending = vec![tree];
    let mut names = Vec::new();
    for _ in 0..2048 {
        let Some(node) = pending.pop() else { break; };
        if let Some(name) = node.get("name").and_then(Value::as_string)
            && name.ends_with("-display") && name.len() <= 48
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !names.iter().any(|known| known == name)
        {
            names.push(name.to_owned());
            if names.len() == 4 { break; }
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            pending.extend(children.iter().take(2048).filter_map(Value::as_dictionary));
        }
    }
    names
}

fn quantity(values: &Dictionary, key: &str) -> Option<u32> {
    let number: u32 = values.get(key)?.as_unsigned_integer()?.try_into().ok()?;
    (number <= 100_000).then_some(number)
}

fn panel_serial(text: &str) -> Option<String> {
    (text.len() == 18 && text.as_bytes()[0].is_ascii_uppercase())
        .then(|| identifier(&Value::from(text))).flatten()
}

fn display_certificate_serial(node: &Dictionary) -> Option<String> {
    let name = platform::certificate_subject_name(node.get("certificate")?.as_data()?)?;
    let (serial, chip) = name.split_once('-')?;
    if chip.len() != 12 || !chip.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    panel_serial(serial)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn battery_diagnostics_preserves_zero_cycles_and_rejects_unusable_capacity() {
        let data: Dictionary = [
            ("DesignCapacity", Value::from(0_u64)),
            ("FullChargeCapacity", Value::from(3680_u64)),
        ].into_iter().collect();
        let values: Dictionary = [
            ("CycleCount", Value::from(0_u64)),
            ("AppleRawBatteryVoltage", Value::from(-1_i64)),
            ("BatteryData", Value::Dictionary(data)),
        ].into_iter().collect();
        let battery = BatteryDiagnostics::from_registry(&values, Some(123));
        assert_eq!(battery.status, BatteryStatus::Reported);
        assert_eq!(battery.cycle_count, Some(0));
        assert_eq!(battery.voltage_mv, None);
        assert_eq!(battery.design_capacity_mah, None);
        assert_eq!(battery.full_charge_capacity_mah, Some(3680));
        assert_eq!(battery.capacity_ratio_percent, None);
        assert_eq!(DeviceDetails::smoke_fixture().battery.capacity_ratio_percent, Some(92));
        assert_eq!(DeviceDetails::empty_battery_fixture().battery.status, BatteryStatus::NotReported);
        assert_eq!(BatteryDiagnostics::default().status, BatteryStatus::Unavailable);
    }

    #[test]
    fn ignores_placeholder_serials_and_preserves_named_component_sources() {
        let values: Dictionary = [
            ("MLBSerialNumber", Value::from("ABC123456789")),
            ("PanelSerialNumber", Value::from("000000000000")),
            ("FrontFacingCameraModuleSerialNumber", Value::Data(b"XY987654\0".to_vec())),
        ].into_iter().collect();
        let mut components = Vec::new();
        copy_component(&mut components, &values, "MobileGestalt");
        add(&mut components, "board_serial", Some("ABC123000000".into()), "Other");
        assert_eq!(components.len(), 2);
        assert_eq!(components[0].value, "ABC123456789");
        assert_eq!(components[1].key, "front_camera_serial");
        assert!(panel_serial("PANEL").is_none());
        assert!(panel_serial("G9N012345678901234").is_some());
    }

    #[test]
    fn parses_disk_usage_and_discards_out_of_range_available() {
        assert!(storage_usage(&Dictionary::new()).is_none());
        let full: Dictionary = [
            ("TotalDiskCapacity", Value::from(128_000_000_000_u64)),
            ("TotalDataCapacity", Value::from(110_000_000_000_u64)),
            ("TotalDataAvailable", Value::from(68_500_000_000_u64)),
            ("TotalSystemCapacity", Value::from(18_000_000_000_u64)),
            ("TotalSystemAvailable", Value::from(2_400_000_000_u64)),
        ].into_iter().collect();
        let parsed = storage_usage(&full).expect("expected disk usage");
        assert_eq!(parsed.total_disk_bytes, Some(128_000_000_000));
        assert_eq!(parsed.data_available_bytes, Some(68_500_000_000));
        assert_eq!(parsed.system_available_bytes, Some(2_400_000_000));
        assert_eq!(parsed.source, "Lockdown / com.apple.disk_usage");

        let invalid_avail: Dictionary = [
            ("TotalDataCapacity", Value::from(100_u64)),
            ("TotalDataAvailable", Value::from(200_u64)),
            ("TotalSystemCapacity", Value::from(50_u64)),
            ("TotalSystemAvailable", Value::from(60_u64)),
        ].into_iter().collect();
        let clamped = storage_usage(&invalid_avail).expect("capacity alone should still parse");
        assert_eq!(clamped.data_capacity_bytes, Some(100));
        assert_eq!(clamped.data_available_bytes, None);
        assert_eq!(clamped.system_available_bytes, None);
    }

    #[tokio::test]
    async fn relay_reads_named_parts_when_mobile_gestalt_is_deprecated() {
        let (client, mut server) = tokio::io::duplex(4096);
        let fixture = tokio::spawn(async move {
            while let Ok(size) = server.read_u32().await {
                let mut request = vec![0; size as usize];
                server.read_exact(&mut request).await.unwrap();
                let request: Dictionary = plist::from_bytes(&request).unwrap();
                let operation = request["Request"].as_string().unwrap();
                let battery = request.get("EntryName").and_then(Value::as_string) == Some("AppleSmartBattery");
                let payload: Dictionary = if battery {
                    [("Serial", Value::from("BATTERY0123")), ("CycleCount", 23_u64.into())].into_iter().collect()
                } else if operation == "MobileGestalt" {
                    [("Status", Value::from("MobileGestaltDeprecated")),
                     ("MLBSerialNumber", Value::from("INVALID0123"))].into_iter().collect()
                } else {
                    Dictionary::new()
                };
                let diagnostics = [(operation, Value::Dictionary(payload))].into_iter().collect();
                let reply: Dictionary = [
                    ("Status", Value::from("Success")),
                    ("Diagnostics", Value::Dictionary(diagnostics)),
                ].into_iter().collect();
                let mut bytes = Vec::new();
                plist::to_writer_xml(&mut bytes, &reply).unwrap();
                server.write_u32(bytes.len() as u32).await.unwrap();
                server.write_all(&bytes).await.unwrap();
            }
        });
        let mut relay = Relay { stream: Some(Box::new(client)) };
        let mut details = DeviceDetails::default();
        relay.read_components(&mut details).await;
        drop(relay);
        fixture.await.unwrap();
        assert_eq!(details.components.len(), 1);
        assert_eq!(details.components[0].key, "battery_serial");
        assert_eq!(details.properties[0].value, "23");
    }

    #[tokio::test]
    #[ignore = "requires explicit permission to read the sole attached USB device"]
    async fn audit_attached_usb_device_read_only() {
        let devices = timeout(Duration::from_secs(3), UsbMux::default().devices())
            .await.expect("USB enumeration timed out").expect("USB enumeration failed");
        assert_eq!(devices.len(), 1, "Expected exactly one authorized attached USB device");
        let details = read(&devices[0]).await.expect("Read-only device details query failed");
        let properties: Vec<_> = details.properties.iter().map(|field| field.key).collect();
        let components: Vec<_> = details.components.iter().map(|field| (field.key, field.source)).collect();
        println!("Read-only USB audit: {properties:?}");
        println!("Readable component fields: {components:?}");
        assert!(properties.contains(&"serial_number"), "The device serial number was not returned");
    }
}

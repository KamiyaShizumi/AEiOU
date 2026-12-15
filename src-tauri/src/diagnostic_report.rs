// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Deserialize;
use tauri::{State, WebviewWindow};

use crate::{Desktop, ensure_directory, folder_picker, local_tools::{self, LocalError}, usb_link::Link};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Connection { Connected, Disconnected }

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Trust { Trusted, TrustRequired, Locked, Unknown }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Battery {
    cycle_count: Option<u32>,
    voltage_mv: Option<u32>,
    design_capacity_mah: Option<u32>,
    full_charge_capacity_mah: Option<u32>,
    capacity_ratio_percent: Option<u32>,
    simulated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Storage { total_bytes: Option<u64>, available_bytes: Option<u64> }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Input {
    connection: Connection,
    trust: Trust,
    model: Option<String>,
    version: Option<String>,
    os_version: Option<String>,
    battery_level: Option<u8>,
    battery: Option<Battery>,
    storage: Option<Storage>,
    link: Option<Link>,
}

#[tauri::command]
pub(crate) async fn save_diagnostic_report(
    window: WebviewWindow, desktop: State<'_, Desktop>, input: Input, simplified_chinese: bool,
) -> Result<Option<String>, LocalError> {
    let _permit = local_tools::slot(&desktop)?;
    let audit = desktop.workflow_audit.map(|_| desktop.data_dir.join("synthetic-exports"));
    if let Some(folder) = &audit { ensure_directory(folder).map_err(|_| LocalError::InvalidOutput)?; }
    let start = audit.clone();
    let Some(output) = local_tools::pick(window, move |owner| {
        folder_picker::save_diagnostic_report(owner, start.as_deref(), simplified_chinese)
    }).await? else { return Ok(None); };
    tauri::async_runtime::spawn_blocking(move || {
        let text = render(&input, simplified_chinese, audit.is_some());
        local_tools::save_new_file(&output, audit.as_deref(), "txt", text.as_bytes()).map(Some)
    }).await.map_err(|_| LocalError::Unavailable)?
}

fn model(value: &str) -> bool {
    ["iPhone", "iPad", "iPod"].into_iter().any(|name| {
        value.strip_prefix(name).and_then(|rest| rest.split_once(','))
            .is_some_and(|(a,b)| [a,b].iter().all(|n| (1..=3).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit())))
    })
}

fn os_version(value: &str) -> bool {
    let parts: Vec<_> = value.split('.').take(4).collect();
    (2..=3).contains(&parts.len())
        && parts.iter().all(|n| (1..=3).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
}

fn render(input: &Input, chinese: bool, synthetic: bool) -> String {
    let tr = |zh, en| if chinese { zh } else { en };
    let unknown = tr("未取得", "Unavailable");
    let value = |number: Option<u64>, unit: &str| number.map_or_else(|| unknown.into(), |number| format!("{number}{unit}"));
    let connected = matches!(input.connection, Connection::Connected);
    let authorized = connected && matches!(input.trust, Trust::Trusted);
    let model = input.model.as_deref().filter(|name| authorized && model(name)).unwrap_or(unknown);
    let version = input.os_version.as_deref().filter(|name| authorized && os_version(name)).unwrap_or(unknown);
    let status = if connected { tr("已连接", "Connected") } else { tr("已断开", "Disconnected") };
    let trust = match (&input.trust, connected) {
        (_, false) | (Trust::Unknown, _) => unknown,
        (Trust::Trusted, true) => tr("已信任", "Trusted"),
        (Trust::TrustRequired, true) => tr("等待信任", "Trust required"),
        (Trust::Locked, true) => tr("已锁定", "Locked"),
    };

    let battery = input.battery.as_ref().filter(|_| authorized);
    let storage = input.storage.as_ref().filter(|_| authorized);
    let link = input.link.as_ref().filter(|_| authorized);
    let [speed, source, port, capability, connector] =
        link.map(|reading| reading.report_fields(chinese)).unwrap_or([unknown; 5]);
    let battery_source = match battery.map(|reflected| reflected.simulated) {
        Some(true) if synthetic => tr("合成夹具", "Synthetic fixture"),
        Some(false) => "IORegistry / AppleSmartBattery",
        _ => unknown,
    };

    let mut lines = vec![
        tr("AEiOU 脱敏设备诊断报告", "AEiOU Redacted Device Diagnostics").to_owned(),

    ];
    if let Some(build) = input.version.as_deref().filter(|build| {
        let parts: Vec<_> = build.split('.').take(5).collect();
        parts.len() == 4 && parts.iter().all(|n| (1..=5).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
    }) {
        lines.push(format!("AEiOU {build}"));
    }
    if synthetic { lines.push(tr("合成验收", "Synthetic audit").into()); }
    let mut field = |zh: &str, en: &str, data: &str| {
        let label = if chinese { zh } else { en };
        lines.push(format!("{label}  {data}"));
    };
    field("连接", "Connection", status);
    field("信任", "Trust", trust);
    field("型号", "Model", model);
    field("iOS 版本", "iOS version", version);
    field("电池电量", "Battery level", &value(input.battery_level.filter(|level| authorized && *level <= 100).map(u64::from), "%"));
    field("电量来源", "Level source", if authorized && input.battery_level.is_some_and(|level| level <= 100)
        { if synthetic { tr("合成夹具", "Synthetic fixture") } else { "Lockdown / com.apple.mobile.battery" } }
        else { unknown });
    field("循环次数", "Cycle count", &value(battery.and_then(|b| b.cycle_count).map(u64::from), ""));
    field("电池电压", "Battery voltage", &value(battery.and_then(|b| b.voltage_mv).map(u64::from), " mV"));
    field("设计容量", "Design capacity", &value(battery.and_then(|b| b.design_capacity_mah).map(u64::from), " mAh"));
    field("满充容量", "Full charge capacity", &value(battery.and_then(|b| b.full_charge_capacity_mah).map(u64::from), " mAh"));
    field("最大容量估算", "Estimated maximum capacity", &value(battery.and_then(|b| b.capacity_ratio_percent).map(u64::from), "%"));
    field("电池详情来源", "Battery details source", battery_source);
    field("总存储", "Total storage", &value(storage.and_then(|s| s.total_bytes), " B"));
    field("可用数据空间", "Available data storage", &value(storage.and_then(|s| s.available_bytes), " B"));
    field("存储来源", "Storage source", if storage.is_some() { "Lockdown / com.apple.disk_usage" } else { unknown });
    field("USB 协商速率", "USB negotiated speed", speed);
    field("设备报告的速率能力", "Reported device speed capability", capability);
    field("当前集线器端口能力", "Current USB hub port", port);
    field("集线器端口类型", "USB hub connector type", connector);
    field("USB 数据来源", "USB source", source);
    lines.join("\r\n") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omits_unrecognized_strings_and_rejects_identifier_fields() {
        let input: Input = serde_json::from_str(r#"{"connection":"connected","trust":"trusted",
            "model":"Private Device Name","osVersion":"curl example","batteryLevel":50}"#).unwrap();
        let report = render(&input, false, true);
        assert!(!report.contains("Private Device Name"));
        assert!(!report.contains("curl"));
        assert!(report.contains("50%"));
        assert!(report.contains("Synthetic audit"));
        assert!(serde_json::from_str::<Input>(r#"{"connection":"connected","trust":"trusted","serial":"PRIVATE"}"#).is_err());
    }
}

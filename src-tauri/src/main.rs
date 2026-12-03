// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod backup;
mod devices;
mod platform;
mod usb;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use serde::Serialize;
use tauri::{Manager, State, WebviewWindowBuilder};
use uuid::Uuid;

use backup::{BackupError, BackupMode, BackupStore, BackupTask};
use devices::{DeviceView, Devices};

struct Desktop {
    data_dir: PathBuf,
    smoke_test: bool,
    devices: Devices,
    backups: Arc<BackupStore>,
}

fn trace_smoke(path: &Path, message: &str) {
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopStatus {
    data_dir: String,
    backup_dir: String,
    apple_service: &'static str,
    webview_version: Option<String>,
    smoke_test: bool,
}

#[tauri::command]
fn desktop_status(desktop: State<'_, Desktop>) -> DesktopStatus {
    if desktop.smoke_test {
        trace_smoke(&desktop.data_dir.join("desktop-smoke.log"), "desktop_status");
    }
    DesktopStatus {
        data_dir: desktop.data_dir.to_string_lossy().into_owned(),
        backup_dir: desktop.backups.root().to_string_lossy().into_owned(),
        apple_service: platform::apple_service_status(),
        webview_version: tauri::webview_version().ok(),
        smoke_test: desktop.smoke_test,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeSnapshot {
    connection: &'static str,
    apple_service: &'static str,
    devices: Vec<DeviceView>,
    backups: Vec<BackupTask>,
}

#[tauri::command]
async fn desktop_snapshot(desktop: State<'_, Desktop>) -> Result<NativeSnapshot, BackupError> {
    if desktop.smoke_test {
        trace_smoke(&desktop.data_dir.join("desktop-smoke.log"), "desktop_snapshot");
        return Ok(NativeSnapshot { connection: "ready", apple_service: "unavailable", devices: vec![], backups: vec![] });
    }
    let service = platform::apple_service_status();
    let connection = desktop.devices.refresh(service, &desktop.backups).await;
    let ids = desktop.devices.ids();
    Ok(NativeSnapshot {
        connection,
        apple_service: service,
        devices: desktop.devices.views(&desktop.backups),
        backups: desktop.backups.tasks(|udid| ids.get(&udid.to_ascii_lowercase()).cloned()),
    })
}

#[tauri::command]
fn begin_backup(desktop: State<'_, Desktop>, device_id: String, mode: BackupMode) -> Result<BackupTask, BackupError> {
    if desktop.smoke_test || platform::apple_service_status() != "running" {
        return Err(BackupError::BackendUnavailable);
    }
    let (target, model) = desktop.devices.target(&device_id)?;
    desktop.backups.start(target, device_id, model, mode)
}

#[tauri::command]
fn cancel_backup(desktop: State<'_, Desktop>, task_id: Uuid) -> Result<BackupTask, BackupError> {
    desktop.backups.cancel(task_id)
}

#[tauri::command]
fn finish_desktop_smoke(desktop: State<'_, Desktop>, app: tauri::AppHandle) -> Result<(), &'static str> {
    if !desktop.smoke_test {
        return Err("Smoke test mode is inactive");
    }
    trace_smoke(&desktop.data_dir.join("desktop-smoke.log"), "finish_desktop_smoke");
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn open_developer_profile() -> Result<(), &'static str> {
    platform::open_developer_profile().map_err(|_| "The default browser could not be opened")
}

fn ensure_directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {},
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || platform::is_redirected_directory(&metadata) {
        return Err(io::Error::other("The AEiOU data directory must be a local directory"));
    }
    Ok(())
}

fn main() {
    let smoke_test = std::env::args_os().any(|arg| arg == "--smoke-test");
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            desktop_status,
            desktop_snapshot,
            begin_backup,
            cancel_backup,
            finish_desktop_smoke,
            open_developer_profile
        ])
        .setup(move |app| {
            let exe = std::env::current_exe()?;
            let app_dir = exe.parent().ok_or_else(|| io::Error::other("AEiOU's directory is unavailable"))?;
            let data_dir = app_dir.join("data");
            let webview_dir = data_dir.join("webview");
            ensure_directory(&data_dir)?;
            ensure_directory(&webview_dir)?;
            let smoke_log = data_dir.join("desktop-smoke.log");
            if smoke_test {
                trace_smoke(&smoke_log, "setup");
            }
            let backups = Arc::new(BackupStore::new(&data_dir));
            app.manage(Desktop { data_dir, smoke_test, devices: Devices::default(), backups });
            let window = app.config().app.windows.first()
                .ok_or_else(|| io::Error::other("AEiOU's window configuration is unavailable"))?;
            WebviewWindowBuilder::from_config(app.handle(), window)?
                .data_directory(webview_dir)
                .visible(!smoke_test)
                .enable_clipboard_access()
                .on_page_load(move |_, payload| {
                    if smoke_test {
                        trace_smoke(&smoke_log, &format!("page_load: {:?}", payload.event()));
                    }
                })
                .on_navigation(|url| {
                    url.port().is_none() && matches!(
                        (url.scheme(), url.host_str()),
                        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
                    )
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        if smoke_test {
            if let Ok(path) = std::env::current_exe() {
                trace_smoke(&path.with_file_name("desktop-startup-error.log"), &error.to_string());
            }
        }
        eprintln!("AEiOU: {error}");
        std::process::exit(1);
    }
}

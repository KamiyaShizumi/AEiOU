// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod platform;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use serde::Serialize;
use tauri::{Manager, State, WebviewWindowBuilder};

struct Desktop {
    data_dir: PathBuf,
    smoke_test: bool,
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
        apple_service: platform::apple_service_status(),
        webview_version: tauri::webview_version().ok(),
        smoke_test: desktop.smoke_test,
    }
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
            app.manage(Desktop { data_dir, smoke_test });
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

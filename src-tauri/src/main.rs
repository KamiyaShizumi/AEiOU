// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod backup;
mod device_details;
mod diagnostic_report;
mod device_files;
mod device_file_save;
mod devices;
mod folder_picker;
mod home_screen;
mod installed_apps;
mod local_tools;
mod media_destination;
mod media_export;
mod media_fixture;
mod live_photo;
mod live_photo_format;
mod photo_index;
mod photo_preview;
mod platform;
mod thumbnail;
mod toolbox;
mod usb;
mod usb_link;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use serde::Serialize;
use tauri::{Manager, State, WebviewWindowBuilder};
use uuid::Uuid;

use backup::{BackupError, BackupInspection, BackupMode, BackupStore, BackupTask, ManifestListing};
use device_details::DeviceDetails;
use devices::{DeviceView, Devices};

struct Desktop {
    data_dir: PathBuf,
    encrypted_backups: backup::encrypted::EncryptedBackups,
    backup_batches: backup::batch::Batches,
    smoke_test: bool,
    photo_preview: bool,
    media_audit: bool,
    battery_audit: bool,
    backup_audit: bool,
    workflow_audit: Option<&'static str>,
    media_exports: media_export::MediaExports,
    device_files: device_file_save::FileSaves,
    thumbnail_jobs: thumbnail::ThumbnailJobs,
    toolbox_slot: Arc<tokio::sync::Semaphore>,
    link_slot: Arc<tokio::sync::Semaphore>,
    duplicate_folders: toolbox::DuplicateFolders,
    local_browser: local_tools::Browser,
    export_task: photo_preview::ExportTask,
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
    photo_preview: bool,
    media_audit: bool,
    workflow_audit: bool,
    apps_audit: bool,
    files_audit: bool,
}

#[tauri::command]
fn desktop_status(desktop: State<'_, Desktop>) -> DesktopStatus {
    if desktop.smoke_test {
        trace_smoke(&desktop.data_dir.join("desktop-smoke.log"), "desktop_status");
    }
    DesktopStatus {
        data_dir: desktop.data_dir.to_string_lossy().into_owned(),
        backup_dir: if desktop.backup_audit || desktop.workflow_audit.is_some() { "Synthetic Backups".into() }
            else { desktop.backups.root().to_string_lossy().into_owned() },
        apple_service: desktop.workflow_audit.map(workflow_service)
            .unwrap_or_else(|| if desktop.photo_preview { "unavailable" } else { platform::apple_service_status() }),
        webview_version: tauri::webview_version().ok(),
        smoke_test: desktop.smoke_test,
        photo_preview: desktop.photo_preview,
        media_audit: desktop.media_audit,
        workflow_audit: desktop.workflow_audit.is_some(),
        apps_audit: matches!(desktop.workflow_audit, Some("apps" | "apps-empty")),
        files_audit: desktop.workflow_audit == Some("files"),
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
    }
    if let Some(case) = desktop.workflow_audit {
        let apple_service = workflow_service(case);
        let connection = if case == "scan-error" { "unavailable" } else if apple_service == "running" { "ready" }
            else { "service_unavailable" };
        let devices = match case {
            "ready" => DeviceView::connection_fixtures(),
            "apps" => DeviceView::application_fixtures(),
            "files" => DeviceView::file_fixtures(),
            "links" => DeviceView::link_fixtures(),
            _ => vec![],
        };
        return Ok(NativeSnapshot { connection, apple_service, devices, backups: desktop.backups.tasks(|_| None) });
    }
    if desktop.photo_preview {
        let devices = if desktop.battery_audit {
            vec![
                DeviceView::battery_fixture("fixture-battery", "Synthetic Battery A", Some(0)),
                DeviceView::battery_fixture("fixture-battery-empty", "Synthetic Battery B", None),
                DeviceView::battery_fixture("fixture-battery-error", "Synthetic Battery C", None),
            ]
        } else if desktop.media_audit { vec![DeviceView::media_fixture()] } else { vec![] };
        let backups = if desktop.backup_audit { desktop.backups.tasks(|_| None) } else { vec![] };
        return Ok(NativeSnapshot { connection: "ready", apple_service: "unavailable", devices, backups });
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
async fn begin_backup(desktop: State<'_, Desktop>, device_id: String, mode: BackupMode) -> Result<BackupTask, BackupError> {
    if desktop.photo_preview || platform::apple_service_status() != "running" {
        return Err(BackupError::BackendUnavailable);
    }
    let _access = desktop.devices.lock_scan().await;
    let (target, model) = desktop.devices.target(&device_id)?;
    desktop.backups.start(target, device_id, model, mode)
}

#[tauri::command]
async fn read_device_details(desktop: State<'_, Desktop>, device_id: String) -> Result<DeviceDetails, BackupError> {
    if desktop.smoke_test {
        trace_smoke(&desktop.data_dir.join("desktop-smoke.log"), "read_device_details");
        return Ok(DeviceDetails::smoke_fixture());
    }
    if desktop.workflow_audit.is_some() {
        return if device_id == "fixture-connection-0" { Ok(DeviceDetails::default()) } else { Err(BackupError::OperationUnavailable) };
    }
    if desktop.battery_audit {
        return match device_id.as_str() {
            "fixture-battery" => Ok(DeviceDetails::smoke_fixture()),
            "fixture-battery-empty" => Ok(DeviceDetails::empty_battery_fixture()),
            _ => Err(BackupError::BackendUnavailable),
        };
    }
    if desktop.media_audit && device_id == media_fixture::DEVICE_ID {
        return Ok(DeviceDetails::default());
    }
    if desktop.photo_preview { return Err(BackupError::BackendUnavailable); }
    let _access = desktop.devices.lock_scan().await;
    let target = desktop.devices.details_target(&device_id)?;
    if desktop.backups.active_device().as_ref().is_some_and(|id| id.eq_ignore_ascii_case(&target.udid)) {
        return Err(BackupError::TaskInProgress);
    }
    device_details::read(&target).await.map_err(Into::into)
}

#[tauri::command]
fn cancel_backup(desktop: State<'_, Desktop>, task_id: Uuid) -> Result<BackupTask, BackupError> {
    desktop.backups.cancel(task_id)
}

#[tauri::command]
async fn inspect_local_backup(desktop: State<'_, Desktop>, task_id: Uuid) -> Result<BackupInspection, BackupError> {
    if desktop.photo_preview && !desktop.backup_audit && desktop.workflow_audit.is_none() {
        return Err(BackupError::OperationUnavailable);
    }
    desktop.backups.inspect_selected(task_id).await
}

#[tauri::command]
async fn browse_backup_manifest(desktop: State<'_, Desktop>, task_id: Uuid) -> Result<ManifestListing, BackupError> {
    if desktop.photo_preview && !desktop.backup_audit && desktop.workflow_audit.is_none() {
        return Err(BackupError::OperationUnavailable);
    }
    desktop.backups.browse_selected(task_id).await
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
    platform::open_link(platform::DEVELOPER_URL).map_err(|_| "The default browser could not be opened")
}

#[tauri::command]
fn open_apple_coverage() -> Result<(), &'static str> {
    platform::open_link(platform::COVERAGE_URL).map_err(|_| "The default browser could not be opened")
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

fn workflow_service(case: &str) -> &'static str {
    match case {
        "missing" => "missing",
        "stopped" => "stopped",
        "unknown" => "unavailable",
        _ => "running",
    }
}

fn main() {
    let smoke_test = std::env::args_os().any(|arg| arg == "--smoke-test");
    let media_audit = !smoke_test && std::env::args_os().any(|arg| arg == "--media-export-audit");
    let battery_audit = !smoke_test && !media_audit && std::env::args_os().any(|arg| arg == "--battery-audit");
    let backup_audit = !smoke_test && !media_audit && !battery_audit
        && std::env::args_os().any(|arg| arg == "--backup-inspection-audit");
    let workflow_audit = if smoke_test || media_audit || battery_audit || backup_audit { None } else {
        std::env::args().find_map(|arg| {
            if arg == "--workflow-audit" { return Some("ready"); }
            Some(match arg.strip_prefix("--workflow-audit=")? {
                "missing" => "missing", "stopped" => "stopped", "unknown" => "unknown",
                "scan-error" => "scan-error", "empty" => "empty", "apps" => "apps", "apps-empty" => "apps-empty",
                "files" => "files", "links" => "links", "encrypted" => "encrypted", _ => "ready",
            })
        })
    };
    let photo_preview = smoke_test || media_audit || battery_audit || backup_audit || workflow_audit.is_some()
        || std::env::args_os().any(|arg| arg == "--photo-preview");
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            desktop_status,
            desktop_snapshot,
            installed_apps::list_device_apps,
            home_screen::read_home_screen_layout,
            device_files::list_device_files,
            device_file_save::save_device_file,
            device_file_save::cancel_device_file_save,
            read_device_details,
            begin_backup,
            cancel_backup,
            inspect_local_backup,
            browse_backup_manifest,
            backup::external::open_backup_folder,
            backup::external::open_plain_backup_library,
            backup::external::close_plain_backup_library,
            backup::library::backup_library_page,
            backup::library::backup_library_count,
            backup::library::preview_backup_original,
            backup::library::read_backup_voice_memo,
            backup::library::export_backup_library,
            backup::external::search_backup_folder,
            backup::contacts::backup_contacts_page,
            backup::contacts::export_backup_contact_cards,
            backup::albums::backup_albums_page,
            backup::albums::backup_album_members_page,
            backup::albums::preview_backup_album_member,
            backup::messages::read_backup_messages,
            backup::messages::backup_messages_page,
            backup::messages::preview_backup_message_attachment,
            backup::messages::export_backup_message_attachments,
            backup::messages::export_backup_messages,
            backup::calls::backup_calls_page,
            backup::calendar::backup_calendar_page,
            backup::calendar::export_backup_calendar,
            backup::calls::export_backup_calls,
            backup::notes::read_backup_notes,
            backup::encrypted::choose_encrypted_backup,
            backup::encrypted::unlock_encrypted_backup,
            backup::encrypted::lock_encrypted_backup,
            backup::encrypted::save_encrypted_backup_file,
            backup::album_export::export_backup_album,
            diagnostic_report::save_diagnostic_report,
            usb_link::read_usb_link,
            backup::extract::extract_backup_file,
            backup::batch::export_backup_batch,
            backup::batch::cancel_backup_batch,
            toolbox::find_duplicates,
            toolbox::choose_duplicate_folder,
            local_tools::choose_local_directory,
            local_tools::browse_local_directory,
            local_tools::export_local_directory_report,
            local_tools::convert_local_heic,
            local_tools::convert_local_heic_batch,
            photo_preview::photo_preview_list,
            photo_preview::photo_preview_export,
            photo_preview::photo_preview_cancel,
            photo_index::list_device_photos,
            thumbnail::read_photo_thumbnail,
            thumbnail::cancel_photo_thumbnail,
            live_photo::check_live_photos,
            media_export::choose_photo_destination,
            media_export::export_device_photos,
            media_export::cancel_device_photo_export,
            finish_desktop_smoke,
            open_developer_profile,
            open_apple_coverage
        ])
        .setup(move |app| {
            let exe = std::env::current_exe()?;
            let app_dir = exe.parent().ok_or_else(|| io::Error::other("AEiOU's directory is unavailable"))?;
            let data_dir = app_dir.join(if media_audit { "media-audit-data" }
                else if battery_audit { "battery-audit-data" }
                else if backup_audit { "backup-inspection-data" }
                else if workflow_audit.is_some() { "workflow-audit" }
                else if photo_preview && !smoke_test { "photo-preview-data" } else { "data" });
            let webview_dir = data_dir.join("webview");
            ensure_directory(&data_dir)?;
            ensure_directory(&webview_dir)?;
            let smoke_log = data_dir.join("desktop-smoke.log");
            if smoke_test {
                trace_smoke(&smoke_log, "setup");
            }
            if backup_audit || workflow_audit.is_some() { BackupStore::create_inspection_fixtures(&data_dir)?; }
            if workflow_audit.is_some() {
                toolbox::create_fixtures(&data_dir)?;
                local_tools::create_fixtures(&data_dir)?;
                backup::external::create_fixtures(&data_dir)?;
                backup::contacts::create_fixtures(&data_dir)?;
                backup::albums::create_fixtures(&data_dir)?;
                backup::messages::create_fixtures(&data_dir)?;
                backup::notes::create_fixtures(&data_dir)?;
                if workflow_audit == Some("encrypted") { backup::encrypted::create_fixtures(&data_dir)?; }
            }
            let backups = Arc::new(BackupStore::new(&data_dir));
            app.manage(Desktop {
                data_dir, smoke_test, photo_preview, media_audit, battery_audit, backup_audit, workflow_audit,
                export_task: photo_preview::ExportTask::default(),
                encrypted_backups: backup::encrypted::EncryptedBackups::default(),
                backup_batches: backup::batch::Batches::default(),
                media_exports: media_export::MediaExports::default(),
                device_files: device_file_save::FileSaves::default(),
                thumbnail_jobs: thumbnail::ThumbnailJobs::default(),
                toolbox_slot: Arc::new(tokio::sync::Semaphore::new(1)),
                link_slot: Arc::new(tokio::sync::Semaphore::new(1)),
                duplicate_folders: toolbox::DuplicateFolders::default(),
                local_browser: local_tools::Browser::default(),
                devices: Devices::default(), backups,
            });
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

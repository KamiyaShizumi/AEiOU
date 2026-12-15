// SPDX-License-Identifier: GPL-3.0-or-later

mod storage;
pub(crate) mod extract;
mod staging;
pub(crate) mod batch;
pub(crate) mod library;
pub(crate) mod external;
pub(crate) mod contacts;
pub(crate) mod albums;
pub(crate) mod album_export;
pub(crate) mod encrypted;
pub(crate) mod notes;
pub(crate) mod messages;
pub(crate) mod calls;
pub(crate) mod calendar;
mod content;

use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ios_core::services::{afc, backup2, notificationproxy};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{Notify, Semaphore};
use uuid::Uuid;

use crate::usb::{DeviceLink, LinkError, UsbDevice, UsbMux};
use storage::StoredBackup;
pub(crate) use storage::{BackupInspection, ManifestListing};

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BackupMode { Full, Incremental }

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BackupError {
    BackendUnavailable, DeviceNotFound, DeviceDisconnected, DeviceLocked, TrustRequired,
    OperationUnavailable, TaskInProgress, TaskNotFound, TaskNotCancellable,
    BackupBaseMissing, BackupEncrypted, BackupInvalid, BackupFailed, StorageUnavailable, Cancelled,
}

impl From<io::Error> for BackupError {
    fn from(_: io::Error) -> Self { Self::StorageUnavailable }
}

impl From<LinkError> for BackupError {
    fn from(error: LinkError) -> Self {
        match error {
            LinkError::Disconnected => Self::DeviceDisconnected,
            LinkError::TrustRequired => Self::TrustRequired,
            LinkError::Locked => Self::DeviceLocked,
            LinkError::Unavailable | LinkError::InvalidResponse
                | LinkError::ServiceProhibited | LinkError::InvalidService => Self::BackendUnavailable,
        }
    }
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Phase { Preparing, Transferring, Committing, Verifying, Completed, Cancelled, Failed }

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupTask {
    id: Uuid,
    device_id: String,
    device_model: Option<String>,
    mode: BackupMode,
    state: Phase,
    can_cancel: bool,
    cancel_requested: bool,
    bytes_transferred: u64,
    total_bytes: Option<u64>,
    bytes_per_second: Option<u64>,
    finished_at: Option<u64>,
    error: Option<BackupError>,
}

struct Job {
    target: UsbDevice,
    mode: BackupMode,
    base: Option<StoredBackup>,
    status: Mutex<BackupTask>,
    bytes: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
    stop: Notify,
}

impl Job {
    fn task(&self) -> BackupTask {
        let mut task = self.status.lock().unwrap().clone();
        task.bytes_transferred = self.bytes.load(Ordering::Relaxed);
        task
    }

    fn set_phase(&self, phase: Phase) -> Result<(), BackupError> {
        let mut task = self.status.lock().unwrap();
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(BackupError::Cancelled);
        }
        task.state = phase;
        task.can_cancel = matches!(phase, Phase::Preparing | Phase::Transferring);
        Ok(())
    }
}

#[derive(Default)]
struct Jobs {
    completed: Vec<StoredBackup>,
    recent: Vec<BackupTask>,
    active: Option<Arc<Job>>,
}

pub(crate) struct BackupStore {
    root: PathBuf,
    jobs: Mutex<Jobs>,
    inspection: Arc<Semaphore>,
    external_selection: Mutex<Option<external::SelectedFolder>>,
}

impl BackupStore {
    pub(crate) fn new(data: &Path) -> Self {
        let root = data.join(storage::DIRECTORY);
        let completed = storage::catalog(&root);
        Self { root, jobs: Mutex::new(Jobs { completed, ..Jobs::default() }), inspection: Arc::new(Semaphore::new(1)),
            external_selection: Mutex::new(None) }
    }

    pub(crate) fn root(&self) -> &Path { &self.root }

    pub(crate) fn create_inspection_fixtures(data: &Path) -> io::Result<()> {
        storage::create_inspection_fixtures(data)
    }

    pub(crate) async fn inspect_selected(&self, id: Uuid) -> Result<BackupInspection, BackupError> {
        let entry = self.selected_entry(id)?;
        let permit = self.inspection.clone().try_acquire_owned().map_err(|_| BackupError::TaskInProgress)?;
        let root = self.root.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            storage::inspect(&root, &entry)
        }).await.map_err(|_| BackupError::StorageUnavailable)
    }

    pub(crate) async fn browse_selected(&self, id: Uuid) -> Result<ManifestListing, BackupError> {
        let entry = self.selected_entry(id)?;
        let permit = self.inspection.clone().try_acquire_owned().map_err(|_| BackupError::TaskInProgress)?;
        let root = self.root.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            storage::browse_manifest(&root, &entry).map_err(|issue| match issue {
                BackupInspection::Encrypted => BackupError::BackupEncrypted,
                _ => BackupError::BackupInvalid,
            })
        }).await.map_err(|_| BackupError::StorageUnavailable)?
    }

    fn selected_entry(&self, id: Uuid) -> Result<StoredBackup, BackupError> {
        self.jobs.lock().unwrap().completed.iter().find(|entry| entry.id == id)
            .cloned().ok_or(BackupError::TaskNotFound)
    }

    pub(crate) fn has_base(&self, udid: &str) -> bool {
        self.jobs.lock().unwrap().completed.iter().any(|entry| entry.udid.eq_ignore_ascii_case(udid))
    }

    pub(crate) fn active_device(&self) -> Option<String> {
        self.jobs.lock().unwrap().active.as_ref().map(|job| job.target.udid.clone())
    }

    pub(crate) fn tasks(&self, device_id: impl Fn(&str) -> Option<String>) -> Vec<BackupTask> {
        let jobs = self.jobs.lock().unwrap();
        let mut tasks: Vec<_> = jobs.completed.iter().map(|entry| BackupTask {
            id: entry.id,
            device_id: device_id(&entry.udid).unwrap_or_default(),
            device_model: entry.device_model.clone(),
            mode: entry.mode,
            state: Phase::Completed,
            can_cancel: false,
            cancel_requested: false,
            bytes_transferred: entry.bytes_received,
            total_bytes: None,
            bytes_per_second: None,
            finished_at: Some(entry.finished_at),
            error: None,
        }).collect();
        tasks.extend(jobs.recent.iter().cloned());
        tasks.extend(jobs.active.iter().map(|job| job.task()));
        tasks
    }

    pub(crate) fn start(
        self: &Arc<Self>,
        target: UsbDevice,
        device_id: String,
        device_model: Option<String>,
        mode: BackupMode,
    ) -> Result<BackupTask, BackupError> {
        let mut jobs = self.jobs.lock().unwrap();
        if jobs.active.is_some() { return Err(BackupError::TaskInProgress); }
        let base = if mode == BackupMode::Incremental {
            Some(jobs.completed.iter().rev().find(|entry| entry.udid.eq_ignore_ascii_case(&target.udid))
                .cloned().ok_or(BackupError::BackupBaseMissing)?)
        } else {
            None
        };
        let task = BackupTask {
            id: Uuid::new_v4(), device_id, device_model, mode, state: Phase::Preparing,
            can_cancel: true, cancel_requested: false, bytes_transferred: 0, total_bytes: None,
            bytes_per_second: None, finished_at: None, error: None,
        };
        let job = Arc::new(Job {
            target, mode, base, status: Mutex::new(task.clone()), bytes: Arc::default(),
            cancelled: Arc::default(), stop: Notify::new(),
        });
        jobs.active = Some(Arc::clone(&job));
        drop(jobs);
        let store = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let result = store.run(&job).await;
            let mut jobs = store.jobs.lock().unwrap();
            match result {
                Ok(entry) => jobs.completed.push(entry),
                Err(error) => {
                    let mut task = job.task();
                    task.state = if error == BackupError::Cancelled { Phase::Cancelled } else { Phase::Failed };
                    task.error = (error != BackupError::Cancelled).then_some(error);
                    task.can_cancel = false;
                    task.cancel_requested = false;
                    task.finished_at = Some(now_ms());
                    if jobs.recent.len() >= 20 { jobs.recent.remove(0); }
                    jobs.recent.push(task);
                }
            }
            jobs.active = None;
        });
        Ok(task)
    }

    pub(crate) fn cancel(&self, id: Uuid) -> Result<BackupTask, BackupError> {
        let jobs = self.jobs.lock().unwrap();
        if let Some(job) = &jobs.active {
            let mut task = job.status.lock().unwrap();
            if task.id == id {
                if !task.can_cancel { return Err(BackupError::TaskNotCancellable); }
                task.can_cancel = false;
                task.cancel_requested = true;
                task.bytes_transferred = job.bytes.load(Ordering::Relaxed);
                job.cancelled.store(true, Ordering::Relaxed);
                job.stop.notify_one();
                return Ok(task.clone());
            }
        }
        if jobs.completed.iter().any(|entry| entry.id == id)
            || jobs.recent.iter().any(|task| task.id == id) {
            Err(BackupError::TaskNotCancellable)
        } else {
            Err(BackupError::TaskNotFound)
        }
    }

    async fn run(&self, job: &Job) -> Result<StoredBackup, BackupError> {
        let root = self.root.clone();
        let task = job.task();
        let target = job.target.clone();
        let base = job.base.clone();
        let cancelled = Arc::clone(&job.cancelled);
        let staging = tokio::task::spawn_blocking(move || -> Result<PathBuf, BackupError> {
            if cancelled.load(Ordering::Relaxed) { return Err(BackupError::Cancelled); }
            let staging = storage::create_staging(&root, task.id)?;
            if let Some(base) = base {
                storage::stage_base(&root, &staging, &base, &target.udid, &cancelled)?;
            }
            Ok(staging)
        }).await.map_err(|_| BackupError::StorageUnavailable)??;

        let session = tokio::select! {
            biased;
            _ = job.stop.notified() => return Err(BackupError::Cancelled),
            session = tokio::time::timeout(Duration::from_secs(15), open_backup(&job.target)) =>
                session.map_err(|_| BackupError::BackendUnavailable)??,
        };
        let OpenBackup { stream, mut afc, mut notifications, lock, info } = session;
        let link = CountingLink { stream, bytes: Arc::clone(&job.bytes) };
        let mut client = backup2::Mobilebackup2Client::new(link);
        client.set_operation_timeout(Some(Duration::from_secs(12 * 60 * 60)));
        let result = match job.set_phase(Phase::Transferring) {
            Err(error) => Err(error),
            Ok(()) => tokio::select! {
                biased;
                _ = job.stop.notified() => Err(BackupError::Cancelled),
                result = client.backup(&staging, &job.target.udid, job.mode == BackupMode::Full, &info) =>
                    result.map(|_| ()).map_err(|error| {
                        if ios_core::classify_error(&error) == ios_core::ErrorClass::Disconnected {
                            BackupError::DeviceDisconnected
                        } else {
                            BackupError::BackupFailed
                        }
                    }),
            },
        };
        drop(client);
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            let _ = afc.lock_file(lock, 12).await; // AFC unlock.
            let _ = afc.close_file(lock).await;
            let _ = notifications.post("com.apple.itunes-mobdev.syncDidFinish").await;
        }).await;
        result?;
        job.set_phase(Phase::Committing)?;
        let task = job.task();
        let entry = StoredBackup {
            id: task.id, udid: job.target.udid.clone(), device_model: task.device_model,
            mode: job.mode, bytes_received: task.bytes_transferred, finished_at: now_ms(),
        };
        job.set_phase(Phase::Verifying)?;
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || {
            storage::verify(&staging.join(&entry.udid))?;
            storage::publish(&root, &staging, &entry)?;
            Ok(entry)
        }).await.map_err(|_| BackupError::BackupInvalid)?
    }
}

struct OpenBackup {
    stream: DeviceLink,
    afc: afc::AfcClient<DeviceLink>,
    notifications: notificationproxy::NotificationProxyClient<DeviceLink>,
    lock: u64,
    info: plist::Dictionary,
}

async fn open_backup(target: &UsbDevice) -> Result<OpenBackup, BackupError> {
    let mux = UsbMux::default();
    let attached = mux.devices().await?.into_iter().find(|device| device.udid.eq_ignore_ascii_case(&target.udid))
        .ok_or(BackupError::DeviceDisconnected)?;
    let mut lockdown = mux.lockdown(&attached).await?;
    match lockdown.will_encrypt().await? {
        Some(false) => {}
        Some(true) => return Err(BackupError::BackupEncrypted),
        None => return Err(BackupError::OperationUnavailable),
    }
    let mut info = plist::Dictionary::new();
    for (key, property) in [
        ("Device Name", "DeviceName"), ("Display Name", "DeviceName"),
        ("Product Type", "ProductType"), ("Product Version", "ProductVersion"),
        ("Build Version", "BuildVersion"), ("Serial Number", "SerialNumber"),
    ] {
        if let Some(value) = lockdown.text(property).await { info.insert(key.into(), value.into()); }
    }
    info.insert("Target Identifier".into(), attached.udid.as_str().into());
    info.insert("Unique Identifier".into(), attached.udid.to_ascii_uppercase().into());
    info.insert("Target Type".into(), "Device".into());
    info.insert("Last Backup Date".into(), plist::Value::Date(SystemTime::now().into()));
    let stream = lockdown.service(backup2::SERVICE_NAME).await?;
    let mut afc = afc::AfcClient::new(lockdown.service(afc::SERVICE_NAME).await?);
    let mut notifications = notificationproxy::NotificationProxyClient::new(
        lockdown.service(notificationproxy::SERVICE_NAME).await?,
    );
    let _ = tokio::time::timeout(Duration::from_millis(500), lockdown.close()).await;
    notifications.post("com.apple.itunes-mobdev.syncWillStart").await.map_err(|_| BackupError::BackupFailed)?;
    let acquired: Result<u64, BackupError> = async {
        let lock = afc.open_file("/com.apple.itunes.lock_sync", 2).await.map_err(|_| BackupError::BackupFailed)?;
        notifications.post("com.apple.itunes-mobdev.syncLockRequest").await.map_err(|_| BackupError::BackupFailed)?;
        afc.lock_file(lock, 6).await.map_err(|error| match error {
            afc::AfcError::Status(afc::AfcStatusCode::OpWouldBlock) => BackupError::TaskInProgress,
            _ => BackupError::BackupFailed,
        })?;
        notifications.post("com.apple.itunes-mobdev.syncDidStart").await.map_err(|_| BackupError::BackupFailed)?;
        Ok(lock)
    }.await;
    if acquired.is_err() {
        let _ = notifications.post("com.apple.itunes-mobdev.syncDidFinish").await;
    }
    Ok(OpenBackup { stream, afc, notifications, lock: acquired?, info })
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

struct CountingLink { stream: DeviceLink, bytes: Arc<AtomicU64> }

impl AsyncRead for CountingLink {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let start = buf.filled().len();
        let result = Pin::new(&mut self.stream).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = result {
            self.bytes.fetch_add((buf.filled().len() - start) as u64, Ordering::Relaxed);
        }
        result
    }
}

impl AsyncWrite for CountingLink {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

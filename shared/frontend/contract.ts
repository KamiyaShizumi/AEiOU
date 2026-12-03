// SPDX-License-Identifier: GPL-3.0-or-later

export const contractVersion = "0.3.0";

export type MeasurementKind =
  | "battery_level_percent"
  | "battery_net_power_w"
  | "usb_port_output_power_w"
  | "usb_device_input_power_w"
  | "usb_pd_negotiated_limit_w"
  | "usb_link_speed_mbps";

export type Measurement = { readonly kind: MeasurementKind } & (
  | { readonly status: "available" | "stale"; readonly value: number }
  | { readonly status: "unavailable"; readonly value: null }
);

export type BackupMode = "full" | "incremental";

export interface DeviceSnapshot {
  readonly id: string;
  readonly connection: "connected" | "disconnected";
  readonly trust: "unknown" | "trust_required" | "trusted" | "locked";
  readonly model: string | null;
  readonly osVersion: string | null;
  readonly measurements: readonly Measurement[];
  readonly backupModes: readonly BackupMode[];
}

export type BackupState =
  | "preparing"
  | "transferring"
  | "committing"
  | "verifying"
  | "completed"
  | "cancelled"
  | "failed";

export type BackendErrorCode =
  | "backend_unavailable"
  | "device_not_found"
  | "device_disconnected"
  | "device_locked"
  | "trust_required"
  | "operation_unavailable"
  | "task_in_progress"
  | "task_not_found"
  | "task_not_cancellable"
  | "backup_base_missing"
  | "backup_encrypted"
  | "backup_invalid"
  | "backup_failed"
  | "storage_unavailable";

export interface BackupTask {
  readonly id: string;
  readonly deviceId: string;
  readonly mode: BackupMode;
  readonly state: BackupState;
  readonly canCancel: boolean;
  readonly cancelRequested?: boolean;
  readonly deviceModel?: string | null;
  readonly finishedAt?: number | null;
  readonly bytesTransferred: number;
  readonly totalBytes: number | null;
  readonly bytesPerSecond: number | null;
  readonly error: BackendErrorCode | null;
}

export interface BackendSnapshot {
  readonly contractVersion: typeof contractVersion;
  readonly source: "simulated" | "native";
  readonly devices: readonly DeviceSnapshot[];
  readonly backups: readonly BackupTask[];
}

export type BackendResult<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: BackendErrorCode };

export interface AeiouBackend {
  getSnapshot(): BackendSnapshot;
  subscribe(listener: () => void): () => void;
  startBackup(request: { deviceId: string; mode: BackupMode }): Promise<BackendResult<BackupTask>>;
  cancelBackup(taskId: string): Promise<BackendResult<BackupTask>>;
}

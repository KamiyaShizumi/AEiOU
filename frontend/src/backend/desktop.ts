// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from "@tauri-apps/api/core";
import {
  contractVersion, type AeiouBackend, type BackendErrorCode, type BackendSnapshot, type BackupTask, type DeviceDetails,
} from "../../../shared/frontend/contract.ts";

const appleServiceStates = ["running", "stopped", "missing", "transitioning", "unavailable"] as const;
export type AppleServiceState = (typeof appleServiceStates)[number];

export interface DesktopInfo {
  readonly dataDir: string;
  readonly backupDir: string;
  readonly appleService: AppleServiceState;
  readonly webviewVersion: string | null;
  readonly smokeTest: boolean;
  readonly photoPreview?: boolean;
  readonly mediaAudit?: boolean;
  readonly workflowAudit?: boolean;
  readonly appsAudit?: boolean;
  readonly filesAudit?: boolean;
}

export type DesktopConnection = "checking" | "ready" | "service_unavailable" | "unavailable";
export type DesktopState =
  | { readonly phase: "loading" | "unavailable" }
  | { readonly phase: "ready"; readonly info: DesktopInfo; readonly connection: DesktopConnection };

interface NativeSnapshot {
  readonly connection: Exclude<DesktopConnection, "checking">;
  readonly appleService: AppleServiceState;
  readonly devices: BackendSnapshot["devices"];
  readonly backups: BackendSnapshot["backups"];
}

const emptySnapshot: BackendSnapshot = {
  source: "native",
  contractVersion,
  devices: [],
  backups: [],
};

const errors = new Set<string>([
  "backend_unavailable", "device_not_found", "device_disconnected", "device_locked", "trust_required",
  "operation_unavailable", "task_in_progress", "task_not_found", "task_not_cancellable",
  "backup_base_missing", "backup_encrypted", "backup_invalid", "backup_failed", "storage_unavailable",
] satisfies BackendErrorCode[]);

export function createDesktopBackend() {
  let snapshot = emptySnapshot;
  let inFlight: Promise<NativeSnapshot> | undefined;
  let revision = 0;
  const subscribers = new Set<() => void>();
  const update = (next: BackendSnapshot) => {
    snapshot = next;
    subscribers.forEach(listener => listener());
  };
  const refresh = () => {
    if (inFlight) return inFlight;
    const previousRevision = revision;
    inFlight = invoke<NativeSnapshot>("desktop_snapshot").then(result => {
      if (!result || !Array.isArray(result.devices) || !Array.isArray(result.backups) ||
          !["ready", "service_unavailable", "unavailable"].includes(result.connection) ||
          !appleServiceStates.includes(result.appleService)) {
        throw new Error("Invalid desktop snapshot");
      }
      update({ ...emptySnapshot, devices: result.devices,
        backups: previousRevision === revision ? result.backups : snapshot.backups });
      return result;
    }).catch(error => {
      update({ ...snapshot, devices: snapshot.devices.map(device => ({
        ...device, connection: "disconnected", serialNumber: null, backupModes: [],
        measurements: device.measurements.map(item =>
          item.status === "available" ? { ...item, status: "stale" } : item),
      })) });
      throw error;
    }).finally(() => { inFlight = undefined; });
    return inFlight;
  };
  const backup = async (command: string, args: Record<string, string>) => {
    try {
      const task = await invoke<BackupTask>(command, args);
      revision += 1;
      const remaining = snapshot.backups.filter(item => item.id !== task.id);
      update({ ...snapshot, backups: [...remaining, task] });
      return { ok: true, value: task } as const;
    } catch (error) {
      const code = typeof error === "string" && errors.has(error)
        ? error as BackendErrorCode : "backend_unavailable";
      return { ok: false, error: code } as const;
    }
  };
  const backend: AeiouBackend = {
    getSnapshot: () => snapshot,
    subscribe: listener => {
      subscribers.add(listener);
      return () => { subscribers.delete(listener); };
    },
    startBackup: request => backup("begin_backup", request),
    cancelBackup: taskId => backup("cancel_backup", { taskId }),
    readDeviceDetails: async deviceId => {
      try {
        const details = await invoke<DeviceDetails>("read_device_details", { deviceId });
        return { ok: true, value: details } as const;
      } catch (error) {
        const code = typeof error === "string" && errors.has(error)
          ? error as BackendErrorCode : "backend_unavailable";
        return { ok: false, error: code } as const;
      }
    },
  };
  return { backend, refresh };
}

export async function readDesktopStatus(): Promise<DesktopInfo> {
  const response = await invoke<DesktopInfo>("desktop_status");
  if (
    typeof response?.dataDir !== "string" || !response.dataDir ||
    typeof response.backupDir !== "string" || !response.backupDir ||
    !appleServiceStates.includes(response.appleService) ||
    (response.webviewVersion !== null && typeof response.webviewVersion !== "string") ||
    typeof response.smokeTest !== "boolean"
  ) {
    throw new Error("Invalid AEiOU desktop status");
  }
  return response;
}

export function finishDesktopSmoke(): Promise<void> {
  return invoke("finish_desktop_smoke");
}

export function openDeveloperProfile(): Promise<void> {
  return invoke("open_developer_profile");
}

export function readDeviceDetails(deviceId: string): Promise<DeviceDetails> {
  return invoke("read_device_details", { deviceId });
}

export function openAppleCoverage(): Promise<void> {
  return invoke("open_apple_coverage");
}

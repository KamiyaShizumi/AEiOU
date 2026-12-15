// SPDX-License-Identifier: GPL-3.0-or-later

import { contractVersion } from "./contract.ts";
import type {
  AeiouBackend,
  BackendResult,
  BackendSnapshot,
  BackupTask,
  DeviceDetails,
  DeviceSnapshot,
} from "./contract.ts";

export type MockScenario = "empty" | "trust_required" | "ready" | "disconnected";

const trustedTablet: DeviceSnapshot = {
  id: "sim-tablet",
  connection: "connected",
  trust: "trusted",
  model: "Simulated iPad",
  osVersion: "18.0",
  measurements: [
    { kind: "battery_level_percent", status: "available", value: 72 },
    { kind: "battery_net_power_w", status: "available", value: 0 },
    { kind: "usb_port_output_power_w", status: "unavailable", value: null },
    { kind: "usb_device_input_power_w", status: "unavailable", value: null },
    { kind: "usb_pd_negotiated_limit_w", status: "available", value: 9 },
    { kind: "usb_link_speed_mbps", status: "available", value: 480 },
  ],
  backupModes: ["full", "incremental"],
};

const simulatedTabletDetails: DeviceDetails = {
  properties: [
    { key: "device_name", value: "Simulated iPad", source: "Simulated" },
    { key: "product_type", value: "iPad14,3", source: "Simulated" },
    { key: "model_number", value: "MNXR3CH/A", source: "Simulated" },
    { key: "system_version", value: "18.0", source: "Simulated" },
    { key: "system_build", value: "22A3354", source: "Simulated" },
    { key: "hardware_platform", value: "T8122", source: "Simulated" },
    { key: "architecture", value: "arm64e", source: "Simulated" },
    { key: "serial_number", value: "SIMTAB000001", source: "Simulated" },
    { key: "battery_cycles", value: "212", source: "Simulated" },
    { key: "battery_design", value: "7538 mAh", source: "Simulated" },
    { key: "battery_full_charge", value: "6900 mAh", source: "Simulated" },
  ],
  components: [
    { key: "battery_serial", value: "SIMBAT000001", source: "Simulated" },
    { key: "board_serial", value: "SIMMLB000001", source: "Simulated" },
  ],
  battery: {
    status: "reported",
    source: "Simulated",
    sampledAtUnixMs: 1_700_000_000_000,
    cycleCount: 212,
    voltageMv: null,
    designCapacityMah: 7538,
    fullChargeCapacityMah: 6900,
    capacityRatioPercent: 92,
  },
  storage: {
    totalDiskBytes: 128_000_000_000,
    systemCapacityBytes: 18_000_000_000,
    systemAvailableBytes: 2_400_000_000,
    dataCapacityBytes: 110_000_000_000,
    dataAvailableBytes: 68_500_000_000,
    source: "Simulated",
  },
};

const untrustedPhone: DeviceSnapshot = {
  id: "sim-phone",
  connection: "connected",
  trust: "trust_required",
  model: null,
  osVersion: null,
  measurements: [],
  backupModes: [],
};

const chunkBytes = 4 * 1024 * 1024;
const totalBytes = 2 * chunkBytes;
const activeStates = new Set(["preparing", "transferring", "committing", "verifying"]);

function disconnected(device: DeviceSnapshot): DeviceSnapshot {
  return {
    ...device,
    connection: "disconnected",
    trust: "unknown",
    backupModes: [],
    measurements: device.measurements.map(sample =>
      sample.status === "available" ? { ...sample, status: "stale" } : sample
    ),
  };
}

function initialDevices(scenario: MockScenario): readonly DeviceSnapshot[] {
  switch (scenario) {
    case "empty": return [];
    case "trust_required": return [untrustedPhone];
    case "disconnected": return [disconnected(trustedTablet)];
    case "ready": return [trustedTablet, untrustedPhone];
  }
}

function nextBackupStep(task: BackupTask): BackupTask {
  switch (task.state) {
    case "preparing":
      return { ...task, state: "transferring", bytesTransferred: chunkBytes, bytesPerSecond: chunkBytes };
    case "transferring":
      return task.bytesTransferred < totalBytes
        ? { ...task, bytesTransferred: totalBytes }
        : { ...task, state: "committing", canCancel: false, bytesPerSecond: null };
    case "committing":
      return { ...task, state: "verifying" };
    case "verifying":
      return { ...task, state: "completed" };
    default:
      return task;
  }
}

export interface MockOptions {
  /** Null lets demos or tests advance asynchronously modeled work one step at a time. */
  readonly stepIntervalMs?: number | null;
  readonly scenario?: MockScenario;
}

export function createMockBackend({ scenario = "ready", stepIntervalMs = 450 }: MockOptions = {}) {
  let snapshot: BackendSnapshot = {
    contractVersion,
    source: "simulated",
    devices: initialDevices(scenario),
    backups: [],
  };
  let nextId = 1;
  let disposed = false;
  let stepInterval = stepIntervalMs;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const listeners = new Set<() => void>();

  function publish(devices: BackendSnapshot["devices"], backups: BackendSnapshot["backups"]) {
    snapshot = { ...snapshot, devices, backups };
    listeners.forEach(listener => listener());
    schedule();
  }

  function schedule() {
    const active = snapshot.backups.some(task => activeStates.has(task.state));
    if (!active || disposed || stepInterval === null) {
      clearTimeout(timer);
      timer = undefined;
    } else if (timer === undefined) {
      timer = setTimeout(advance, stepInterval);
    }
  }

  function setStepInterval(interval: number | null) {
    if (stepInterval === interval || disposed) return;
    stepInterval = interval;
    clearTimeout(timer);
    timer = undefined;
    schedule();
  }

  function advance() {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
    if (disposed || !snapshot.backups.some(task => activeStates.has(task.state))) return;
    publish(snapshot.devices, snapshot.backups.map(nextBackupStep));
  }

  function setDeviceConnected(id: string, connected: boolean) {
    if (disposed) return;
    const device = snapshot.devices.find(item => item.id === id);
    const fixture = id === trustedTablet.id ? trustedTablet : untrustedPhone;
    if (!device || (device.connection === "connected") === connected) return;
    const devices = snapshot.devices.map(item =>
      item.id === id ? (connected ? fixture : disconnected(item)) : item
    );
    const backups = connected ? snapshot.backups : snapshot.backups.map(task =>
      task.deviceId === id && activeStates.has(task.state)
        ? { ...task, state: "failed" as const, canCancel: false, bytesPerSecond: null, error: "device_disconnected" as const }
        : task
    );
    publish(devices, backups);
  }

  const backend: AeiouBackend = {
    getSnapshot: () => snapshot,
    subscribe(listener) {
      if (disposed) return () => {};
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    async startBackup({ deviceId, mode }): Promise<BackendResult<BackupTask>> {
      if (disposed) return { ok: false, error: "backend_unavailable" };
      const device = snapshot.devices.find(item => item.id === deviceId);
      if (!device) return { ok: false, error: "device_not_found" };
      if (device.connection === "disconnected") return { ok: false, error: "device_disconnected" };
      if (device.trust !== "trusted") return { ok: false, error: "trust_required" };
      if (!device.backupModes.includes(mode)) return { ok: false, error: "operation_unavailable" };
      if (snapshot.backups.some(task => task.deviceId === deviceId && activeStates.has(task.state))) {
        return { ok: false, error: "task_in_progress" };
      }
      const task: BackupTask = {
        id: `sim-backup-${nextId++}`, deviceId, mode, state: "preparing", canCancel: true,
        bytesTransferred: 0, totalBytes: mode === "full" ? totalBytes : null, bytesPerSecond: null,
        error: null,
      };
      publish(snapshot.devices, [...snapshot.backups, task]);
      return { ok: true, value: task };
    },
    async cancelBackup(taskId): Promise<BackendResult<BackupTask>> {
      if (disposed) return { ok: false, error: "backend_unavailable" };
      const current = snapshot.backups.find(task => task.id === taskId);
      if (!current) return { ok: false, error: "task_not_found" };
      if (!current.canCancel) return { ok: false, error: "task_not_cancellable" };
      const task: BackupTask = { ...current, state: "cancelled", canCancel: false, bytesPerSecond: null };
      publish(snapshot.devices, snapshot.backups.map(item => item.id === taskId ? task : item));
      return { ok: true, value: task };
    },
    async readDeviceDetails(deviceId): Promise<BackendResult<DeviceDetails>> {
      if (disposed) return { ok: false, error: "backend_unavailable" };
      const device = snapshot.devices.find(item => item.id === deviceId);
      if (!device) return { ok: false, error: "device_not_found" };
      if (device.connection === "disconnected") return { ok: false, error: "device_disconnected" };
      if (device.trust !== "trusted") return { ok: false, error: "trust_required" };
      if (device.id === trustedTablet.id) return { ok: true, value: simulatedTabletDetails };
      return { ok: true, value: { properties: [], components: [], storage: null } };
    },
  };

  function dispose() {
    disposed = true;
    schedule();
    listeners.clear();
  }

  return { backend, advance, setDeviceConnected, setStepInterval, dispose };
}

// SPDX-License-Identifier: GPL-3.0-or-later

import type {
  BackendSnapshot,
  DeviceDetails,
  DeviceSnapshot,
  Measurement,
  MeasurementKind,
} from "../../../shared/frontend/contract.ts";
import type { Messages } from "../i18n/messages.ts";

export function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** idx;
  return `${idx === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[idx]}`;
}

export function formatRate(bytesPerSecond: number | null): string {
  if (bytesPerSecond === null) return "—";
  return `${formatBytes(bytesPerSecond)}/s`;
}

export function formatMeasurement(measurement: Measurement | undefined, t: Messages): string {
  if (!measurement || measurement.status === "unavailable") {
    return t.power.unavailableText;
  }
  const unit = t.power.metrics[measurement.kind].unit;
  const formatted = `${measurement.value}${unit === "%" ? "%" : ` ${unit}`}`;
  if (measurement.status === "stale") {
    return `${formatted} (${t.power.staleTag})`;
  }
  return formatted;
}

export function findMeasurement(
  device: DeviceSnapshot | undefined,
  kind: MeasurementKind,
): Measurement | undefined {
  return device?.measurements.find((m) => m.kind === kind);
}

export async function writeClipboard(text: string): Promise<boolean> {
  try {
    if (!navigator.clipboard) return false;
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function buildSanitizedDiagnosticsPayload(
  snapshot: BackendSnapshot,
  device?: DeviceSnapshot,
  details?: DeviceDetails,
): string {
  const currentDetails = device?.connection === "connected" && device.trust === "trusted"
    ? details
    : undefined;
  const battery = currentDetails?.battery;
  return JSON.stringify(
    {
      product: "AEiOU",
      contractVersion: snapshot.contractVersion,
      source: snapshot.source,
      build: {
        version: __AEIOU_BUILD_INFO__.version,
        utcIsoWeek: __AEIOU_BUILD_INFO__.utcIsoWeek,
        builtAtUtc: __AEIOU_BUILD_INFO__.builtAtUtc,
        gitCommit: __AEIOU_BUILD_INFO__.gitCommit,
        buildTarget: __AEIOU_BUILD_INFO__.buildTarget,
      },
      device: device
        ? {
            connection: device.connection,
            trust: device.trust,
            model: device.model,
            osVersion: device.osVersion,
            backupModes: device.backupModes,
            measurements: device.measurements.map(({ kind, status, value, source }) => ({ kind, status, value, source })),
            storage: currentDetails?.storage ?? null,
            battery: battery
              ? {
                  status: battery.status,
                  source: battery.source,
                  sampledAtUnixMs: battery.sampledAtUnixMs,
                  cycleCount: battery.cycleCount,
                  voltageMv: battery.voltageMv,
                  designCapacityMah: battery.designCapacityMah,
                  fullChargeCapacityMah: battery.fullChargeCapacityMah,
                  capacityRatioPercent: battery.capacityRatioPercent,
                }
              : null,
          }
        : null,
    },
    null,
    2,
  );
}

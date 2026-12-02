// SPDX-License-Identifier: GPL-3.0-or-later

import type {
  BackendSnapshot,
  DeviceSnapshot,
  Measurement,
  MeasurementKind,
} from "../../../shared/frontend/contract.ts";
import type { Messages } from "../i18n/messages.ts";

export function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** idx;
  return `${idx === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[idx]}`;
}

export function formatRate(bytesPerSecond: number | null): string {
  if (bytesPerSecond === null) return "—";
  return `${formatBytes(bytesPerSecond)}/s`;
}

export function formatMeasurementValue(measurement: Measurement | undefined, t: Messages): string {
  if (!measurement || measurement.status === "unavailable") {
    return t.diagnostics.unavailableText;
  }
  const unit = t.diagnostics.metrics[measurement.kind].unit;
  const formatted = `${measurement.value}${unit === "%" ? "%" : ` ${unit}`}`;
  if (measurement.status === "stale") {
    return `${formatted} (${t.diagnostics.stalePrefix})`;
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
): string {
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
            measurements: device.measurements,
          }
        : null,
    },
    null,
    2,
  );
}

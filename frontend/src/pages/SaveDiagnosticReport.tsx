// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceDetails, DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { findMeasurement } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import type { UsbLink } from "./UsbLinkSection.tsx";

export function SaveDiagnosticReport({ device, details, link }: {
  readonly device: DeviceSnapshot;
  readonly details?: DeviceDetails;
  readonly link?: UsbLink;
}) {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).localDiagnostics;
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<string>();

  async function save() {
    if (busy) return;
    const connection = link?.speed === "disconnected" ? "disconnected" : device.connection;
    const authorized = connection === "connected" && device.trust === "trusted";
    const battery = authorized ? details?.battery : undefined;
    const storage = authorized ? details?.storage : undefined;
    const level = authorized ? findMeasurement(device, "battery_level_percent") : undefined;
    const input = {
      version: __AEIOU_BUILD_INFO__.version,
      connection,
      trust: device.trust,
      model: authorized ? device.model : null,
      osVersion: authorized ? device.osVersion : null,
      batteryLevel: level?.status === "available" ? level.value : null,
      battery: battery?.status === "reported" ? {
        cycleCount: battery.cycleCount, voltageMv: battery.voltageMv, designCapacityMah: battery.designCapacityMah,
        fullChargeCapacityMah: battery.fullChargeCapacityMah, capacityRatioPercent: battery.capacityRatioPercent,
        simulated: battery.source === "Simulated",
      } : null,
      storage: storage ? { totalBytes: storage.totalDiskBytes, availableBytes: storage.dataAvailableBytes } : null,
      link: authorized ? link ?? null : null,
    };
    setBusy(true);
    setFeedback(undefined);
    try {
      const result = await invoke<string | null>("save_diagnostic_report", { input, simplifiedChinese: locale === "zh-CN" });
      setFeedback(result ? labels.saved(result) : labels.cancelled);
    } catch (error) {
      setFeedback(error === "exists" ? labels.exists : labels.failed);
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={busy}>
      <Button variant="quiet" disabled={busy} onClick={() => void save()}>{labels.action}</Button>
      <p className="page-sub" role="status">{busy ? labels.saving : feedback}</p>
    </section>
  );
}

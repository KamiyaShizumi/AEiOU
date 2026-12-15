// SPDX-License-Identifier: GPL-3.0-or-later

import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import type { DeviceDetailsState } from "../hooks/useDeviceDetails.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { FactList, type FactRow } from "../ui/FactList.tsx";
import { CopyIcon } from "../ui/Icon.tsx";

export function BatteryDiagnosticsSection({
  device,
  detailsState,
  onCopyReport,
}: {
  readonly device: DeviceSnapshot;
  readonly detailsState: DeviceDetailsState & { readonly retry: () => void };
  readonly onCopyReport: () => void;
}) {
  const { t, locale } = useI18n();
  const labels = t.power.battery;
  const battery = detailsState.phase === "ready" ? detailsState.details.battery : undefined;
  const connectionReady = device.connection === "connected" && device.trust === "trusted";
  const rows: FactRow[] = [];
  let status;

  if (device.connection === "disconnected") {
    status = t.backups.disabledReasons.disconnected;
  } else if (device.trust === "trust_required") {
    status = t.backups.disabledReasons.trustRequired;
  } else if (device.trust === "locked") {
    status = t.backups.disabledReasons.locked;
  } else if (!connectionReady) {
    status = t.backups.disabledReasons.unknownTrust;
  } else if (detailsState.phase === "loading") {
    status = labels.reading;
  } else if (!battery || battery.status === "unavailable") {
    status = labels.unavailable;
  } else if (battery.status === "not_reported") {
    status = labels.notReported;
  } else {
    const readings = [
      ["battery_cycles", battery.cycleCount, "", "CycleCount"],
      ["battery_voltage", battery.voltageMv, " mV", "AppleRawBatteryVoltage"],
      ["battery_design", battery.designCapacityMah, " mAh", "BatteryData.DesignCapacity"],
      ["battery_full_charge", battery.fullChargeCapacityMah, " mAh", "BatteryData.FullChargeCapacity"],
    ] as const;
    const missing: string[] = [];
    for (const [key, reading, unit, field] of readings) {
      if (reading !== null) {
        rows.push({ key, label: t.overview.fields[key], value: `${reading}${unit}`, source: `${battery.source} / ${field}` });
      } else {
        missing.push(t.overview.fields[key]);
      }
    }
    if (missing.length) status = labels.missing(new Intl.ListFormat(locale).format(missing));
    if (battery.capacityRatioPercent !== null) {
      rows.push({
        key: "capacity_ratio",
        label: t.overview.estimatedHealthLabel,
        value: t.overview.estimatedHealthValue(battery.capacityRatioPercent),
        source: labels.estimateSource,
      });
    }
    if (battery.sampledAtUnixMs !== null) {
      const time = new Date(battery.sampledAtUnixMs);
      const formatter = new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "medium" });
      rows.push({
        key: "sample_time",
        label: labels.sampledAt,
        value: <time dateTime={time.toISOString()}>{formatter.format(time)}</time>,
      });
    }
  }

  return (
    <section className="section-block" aria-label={labels.heading}>
      <h2 className="section-heading">{labels.heading}</h2>
      {status && <p className="page-sub" role="status">{status}</p>}
      <FactList rows={rows} />
      <div className="overview-actions">
        {connectionReady && (
          <Button
            size="sm"
            variant="quiet"
            disabled={detailsState.phase === "loading"}
            onClick={detailsState.retry}
          >
            {labels.readAgain}
          </Button>
        )}
        <Button size="sm" variant="quiet" onClick={onCopyReport}>
          <CopyIcon size={14} />
          {t.power.copyJson}
        </Button>
      </div>
    </section>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import type { DeviceDetails, DeviceSnapshot, DeviceStorage } from "../../../shared/frontend/contract.ts";
import { formatBytes, writeClipboard } from "../backend/format.ts";
import type { DeviceDetailsState } from "../hooks/useDeviceDetails.ts";
import { useI18n } from "../i18n/context.tsx";
import type { PageId } from "../shell/DeviceRail.tsx";
import { Button } from "../ui/Button.tsx";
import { FactList, type FactRow } from "../ui/FactList.tsx";
import { CopyIcon, RefreshIcon } from "../ui/Icon.tsx";
import { DevicePortrait } from "./DevicePortrait.tsx";

const OVERVIEW_FIELD_ORDER = [
  "product_type",
  "model_number",
  "hardware_model",
  "system_version",
  "hardware_platform",
  "architecture",
  "sales_region",
  "modem_firmware",
  "serial_number",
  "battery_cycles",
  "battery_voltage",
  "battery_design",
  "battery_full_charge",
] as const;

function parseMah(value: string | undefined): number | null {
  if (!value) return null;
  const match = /^(\d+)/.exec(value.trim());
  return match ? Number(match[1]) : null;
}

function StorageSection({ storage }: { readonly storage: DeviceStorage }) {
  const { t } = useI18n();
  const total =
    storage.totalDiskBytes ??
    (storage.systemCapacityBytes !== null && storage.dataCapacityBytes !== null
      ? storage.systemCapacityBytes + storage.dataCapacityBytes
      : null);
  const sysUsed =
    storage.systemCapacityBytes !== null && storage.systemAvailableBytes !== null
      ? Math.max(0, storage.systemCapacityBytes - storage.systemAvailableBytes)
      : null;
  const dataUsed =
    storage.dataCapacityBytes !== null && storage.dataAvailableBytes !== null
      ? Math.max(0, storage.dataCapacityBytes - storage.dataAvailableBytes)
      : null;

  const usedSum =
    sysUsed !== null && dataUsed !== null
      ? sysUsed + dataUsed
      : dataUsed ?? sysUsed;

  const sysPct = total && sysUsed !== null ? Math.min(100, (sysUsed / total) * 100) : 0;
  const dataPct = total && dataUsed !== null ? Math.min(100 - sysPct, (dataUsed / total) * 100) : 0;

  return (
    <section className="section-block" aria-label={t.overview.storageHeading}>
      <h2 className="section-heading">{t.overview.storageHeading}</h2>
      {total !== null && usedSum !== null && (
        <div className="storage-summary">
          <span className="tabular">
            {t.overview.storageSummary(formatBytes(usedSum), formatBytes(total))}
          </span>
          <span className="fact-source">{storage.source}</span>
        </div>
      )}
      {total !== null && (sysUsed !== null || dataUsed !== null) && (
        <div className="storage-track" role="img" aria-label={t.overview.storageHeading}>
          {sysPct > 0 && <div className="storage-seg-system" style={{ width: `${sysPct}%` }} />}
          {dataPct > 0 && <div className="storage-seg-data" style={{ width: `${dataPct}%` }} />}
        </div>
      )}
      <div className="storage-legend">
        {sysUsed !== null && (
          <span className="legend-item tabular">
            <span className="legend-swatch" style={{ background: "var(--ink-muted)" }} />
            {t.overview.storageSystem}: {formatBytes(sysUsed)}
          </span>
        )}
        {dataUsed !== null && (
          <span className="legend-item tabular">
            <span className="legend-swatch" style={{ background: "var(--cobalt)" }} />
            {t.overview.storageData}: {formatBytes(dataUsed)}
          </span>
        )}
        {storage.dataAvailableBytes !== null && (
          <span className="legend-item tabular">
            <span className="legend-swatch" style={{ background: "var(--paper-rail)", border: "1px solid var(--rule)" }} />
            {t.overview.storageAvailable}: {formatBytes(storage.dataAvailableBytes)}
          </span>
        )}
      </div>
    </section>
  );
}

export function OverviewPage({
  device,
  detailsState,
  discoveryIssue,
  onRefreshDevices,
  refreshingDevices,
  onNavigate,
  onToast,
}: {
  readonly device?: DeviceSnapshot;
  readonly detailsState: DeviceDetailsState & { readonly retry: () => void };
  readonly discoveryIssue?: string;
  readonly onRefreshDevices?: () => void;
  readonly refreshingDevices?: boolean;
  readonly onNavigate: (page: PageId) => void;
  readonly onToast: (text: string, tone?: "info" | "danger") => void;
}) {
  const { t } = useI18n();

  if (!device) {
    return (
      <div className="empty-state">
        <h1 className="empty-title">{t.overview.emptyTitle}</h1>
        <p className="empty-body">{discoveryIssue ?? t.overview.emptyBody}</p>
        {onRefreshDevices && (
          <Button variant="quiet" disabled={refreshingDevices} onClick={onRefreshDevices}>
            <RefreshIcon size={15} />
            {refreshingDevices ? t.desktop.refreshing : t.desktop.refresh}
          </Button>
        )}
      </div>
    );
  }

  const details: DeviceDetails | undefined =
    detailsState.phase === "ready" ? detailsState.details : undefined;
  const byKey = new Map(details?.properties.map((p) => [p.key, p]) ?? []);

  if (device.connection === "connected" && device.trust === "trusted" &&
      device.serialNumber && !byKey.has("serial_number")) {
    byKey.set("serial_number", {
      key: "serial_number",
      value: device.serialNumber,
      source: "Lockdown",
    });
  }

  const headingName =
    byKey.get("device_name")?.value ?? device.model ?? t.device.unknownModel;

  const subParts: string[] = [];
  if (device.model && device.model !== headingName) subParts.push(device.model);
  if (device.osVersion) subParts.push(`iOS ${device.osVersion}`);
  if (details?.storage?.totalDiskBytes) {
    subParts.push(formatBytes(details.storage.totalDiskBytes));
  }

  const factRows: FactRow[] = [];
  for (const key of OVERVIEW_FIELD_ORDER) {
    const field = byKey.get(key);
    if (!field) continue;
    if (key === "system_version") {
      const build = byKey.get("system_build")?.value;
      factRows.push({
        key,
        label: t.overview.fields[key] ?? key,
        value: build ? `${field.value} (${build})` : field.value,
        source: field.source,
      });
      continue;
    }
    if (key === "serial_number") {
      factRows.push({
        key,
        label: t.overview.fields[key] ?? key,
        value: (
          <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <span>{field.value}</span>
            <Button
              size="sm"
              variant="ghost"
              aria-label={t.overview.copySerial}
              onClick={async () => {
                const ok = await writeClipboard(field.value);
                onToast(ok ? t.overview.copiedSerial : t.app.copyFailed, ok ? "info" : "danger");
              }}
            >
              <CopyIcon size={14} />
              {t.overview.copySerial}
            </Button>
          </span>
        ),
        source: field.source,
      });
      continue;
    }
    factRows.push({
      key,
      label: t.overview.fields[key] ?? key,
      value: field.value,
      source: field.source,
    });
  }

  const designMah = parseMah(byKey.get("battery_design")?.value);
  const fullMah = parseMah(byKey.get("battery_full_charge")?.value);
  const estimate = details?.battery
    ? details.battery.capacityRatioPercent
    : designMah && fullMah ? Math.round((fullMah / designMah) * 100) : null;
  if (estimate !== null) {
    factRows.push({
      key: "estimated_health",
      label: t.overview.estimatedHealthLabel,
      value: t.overview.estimatedHealthValue(estimate),
    });
  }

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{headingName}</h1>
        {subParts.length > 0 && <p className="page-sub tabular">{subParts.join(", ")}</p>}
      </header>

      <div className="overview-grid">
        <DevicePortrait device={device} />

        <div>
          {detailsState.phase === "loading" && (
            <p role="status" className="page-sub" style={{ marginBottom: 14 }}>
              {t.overview.readingDetails}
            </p>
          )}

          {detailsState.phase === "unavailable" && (
            <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 16 }}>
              <span role="status" className="page-sub" style={{ margin: 0 }}>
                {t.overview.detailsUnavailable}
              </span>
              <Button size="sm" variant="quiet" onClick={detailsState.retry}>
                {t.overview.retryDetails}
              </Button>
            </div>
          )}

          <FactList rows={factRows} />

          {details?.storage && <StorageSection storage={details.storage} />}

          <div className="overview-actions">
            <Button variant="primary" onClick={() => onNavigate("backups")}>
              {t.overview.startBackup}
            </Button>
            <Button variant="quiet" onClick={() => onNavigate("power")}>
              {t.overview.viewDiagnostics}
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}

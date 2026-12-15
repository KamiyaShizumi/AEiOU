// SPDX-License-Identifier: GPL-3.0-or-later

import { SaveDiagnosticReport } from "./SaveDiagnosticReport.tsx";
import { UsbLinkSection, type UsbLink } from "./UsbLinkSection.tsx";
import { useEffect, useState } from "react";
import type { DeviceSnapshot, MeasurementKind } from "../../../shared/frontend/contract.ts";
import { openAppleCoverage } from "../backend/desktop.ts";
import { useBackendSnapshot } from "../backend/context.tsx";
import {
  buildSanitizedDiagnosticsPayload,
  findMeasurement,
  formatMeasurement,
  writeClipboard,
} from "../backend/format.ts";
import type { DeviceDetailsState } from "../hooks/useDeviceDetails.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { FactList } from "../ui/FactList.tsx";
import { LinkIcon } from "../ui/Icon.tsx";
import { BatteryDiagnosticsSection } from "./BatteryDiagnosticsSection.tsx";

const MEASUREMENT_ORDER: readonly MeasurementKind[] = [
  "usb_port_output_power_w",
  "usb_link_speed_mbps",
  "usb_pd_negotiated_limit_w",
  "usb_device_input_power_w",
  "battery_net_power_w",
  "battery_level_percent",
];

export function PowerPage({
  device,
  detailsState,
  isDesktop,
  discoveryIssue,
  synthetic,
  onToast,
}: {
  readonly device?: DeviceSnapshot;
  readonly detailsState: DeviceDetailsState & { readonly retry: () => void };
  readonly isDesktop: boolean;
  readonly discoveryIssue?: string;
  readonly synthetic?: boolean;
  readonly onToast: (text: string, tone?: "info" | "danger") => void;
}) {
  const { t } = useI18n();
  const snapshot = useBackendSnapshot();
  const [filterText, setFilterText] = useState("");
  const [link, setLink] = useState<{ key: string; value?: UsbLink }>();
  const deviceKey = JSON.stringify([device?.id, device?.connection, device?.trust, discoveryIssue]);
  useEffect(() => setLink(undefined), [deviceKey]);
  const usb = isDesktop && (
    <UsbLinkSection key={deviceKey} device={device} discoveryIssue={discoveryIssue} synthetic={Boolean(synthetic)}
      onReading={value => setLink({ key: deviceKey, value })} />
  );

  if (!device) {
    return (
      <div>
        <header className="page-header">
          <h1 className="page-title">{t.power.title}</h1>
          <p className="page-sub">{t.power.subtitle}</p>
        </header>
        {isDesktop ? usb : <p className="page-sub">{t.power.selectDeviceFirst}</p>}
      </div>
    );
  }

  const hostOut = findMeasurement(device, "usb_port_output_power_w");
  const linkSpeed = findMeasurement(device, "usb_link_speed_mbps");
  const pdLimit = findMeasurement(device, "usb_pd_negotiated_limit_w");
  const devIn = findMeasurement(device, "usb_device_input_power_w");
  const battNet = findMeasurement(device, "battery_net_power_w");
  const battLevel = findMeasurement(device, "battery_level_percent");

  const query = filterText.trim().toLowerCase();
  const tableRows = MEASUREMENT_ORDER.map((kind) => {
    const measurement = findMeasurement(device, kind);
    const meta = t.power.metrics[kind];
    const status = measurement?.status ?? "unavailable";
    const statusLabel = t.power.statusLabels[status];
    const formatted = formatMeasurement(measurement, t);
    return { kind, label: meta.label, status, statusLabel, formatted };
  }).filter((row) => {
    if (isDesktop && row.kind === "usb_link_speed_mbps") return false;
    if (!query) return true;
    return (
      row.kind.toLowerCase().includes(query) ||
      row.label.toLowerCase().includes(query) ||
      row.statusLabel.toLowerCase().includes(query)
    );
  });

  const details = detailsState.phase === "ready" ? detailsState.details : undefined;
  const componentRows = (details?.components ?? []).map((comp) => ({
    key: comp.key,
    label: t.power.componentFields[comp.key] ?? comp.key,
    value: comp.value,
    source: comp.source,
  }));

  const handleCopyJson = async () => {
    const payload = buildSanitizedDiagnosticsPayload(snapshot, device, details);
    const ok = await writeClipboard(payload);
    onToast(ok ? t.power.copiedJson : t.app.copyFailed, ok ? "info" : "danger");
  };

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{t.power.title}</h1>
        <p className="page-sub">{t.power.subtitle}</p>
      </header>

      {usb}
      {isDesktop && <SaveDiagnosticReport key={`report:${deviceKey}`} device={device} details={details}
        link={link?.key === deviceKey ? link.value : undefined} />}

      <BatteryDiagnosticsSection
        device={device}
        detailsState={detailsState}
        onCopyReport={() => void handleCopyJson()}
      />

      <section aria-label={t.power.chainHeading}>
        <h2 className="section-heading">{t.power.chainHeading}</h2>
        <div className="power-chain">
          <div className="power-node">
            <div className="power-node-head">
              <div>
                <div className="power-node-title">{t.power.nodes.hostPort.title}</div>
                <div className="power-node-loc">{t.power.nodes.hostPort.location}</div>
              </div>
              <div
                className={`power-node-reading${
                  !hostOut || hostOut.status === "unavailable" ? " is-unavailable" : ""
                }`}
              >
                {formatMeasurement(hostOut, t)}
              </div>
            </div>
          </div>

          <div className="power-node">
            <div className="power-node-head">
              <div>
                <div className="power-node-title">{t.power.nodes.cable.title}</div>
                <div className="power-node-loc">{t.power.nodes.cable.location}</div>
              </div>
            </div>
            <div className="power-node-sub tabular">
              {!isDesktop && <span>{t.power.nodes.cable.speedLabel}: {formatMeasurement(linkSpeed, t)}</span>}
              <span>
                {t.power.nodes.cable.pdLimitLabel}: {formatMeasurement(pdLimit, t)}
              </span>
            </div>
          </div>

          <div className="power-node">
            <div className="power-node-head">
              <div>
                <div className="power-node-title">{t.power.nodes.deviceInput.title}</div>
                <div className="power-node-loc">{t.power.nodes.deviceInput.location}</div>
              </div>
              <div
                className={`power-node-reading${
                  !devIn || devIn.status === "unavailable" ? " is-unavailable" : ""
                }`}
              >
                {formatMeasurement(devIn, t)}
              </div>
            </div>
          </div>

          <div className="power-node">
            <div className="power-node-head">
              <div>
                <div className="power-node-title">{t.power.nodes.battery.title}</div>
                <div className="power-node-loc">{t.power.nodes.battery.location}</div>
              </div>
              <div
                className={`power-node-reading${
                  !battNet || battNet.status === "unavailable" ? " is-unavailable" : ""
                }`}
              >
                {formatMeasurement(battNet, t)}
              </div>
            </div>
            <div className="power-node-sub tabular">
              <span>
                {t.power.nodes.battery.levelLabel}: {formatMeasurement(battLevel, t)}
              </span>
              {battLevel?.source && <span className="fact-source">{battLevel.source}</span>}
            </div>
          </div>
        </div>
        <p className="notice-line">{t.power.chainNotice}</p>
      </section>

      <section className="section-block" aria-label={t.power.tableHeading}>
        <h2 className="section-heading">{t.power.tableHeading}</h2>
        <div className="filter-row">
          <input
            type="text"
            className="input"
            aria-label={t.power.filterPlaceholder}
            placeholder={t.power.filterPlaceholder}
            value={filterText}
            onChange={(e) => setFilterText(e.target.value)}
            style={{ width: 280 }}
          />
          {filterText && tableRows.length > 0 && (
            <Button size="sm" variant="ghost" onClick={() => setFilterText("")}>
              {t.power.clearFilter}
            </Button>
          )}
        </div>

        {tableRows.length === 0 ? (
          <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
            <span className="page-sub">{t.power.noFilterMatches}</span>
            <Button size="sm" variant="quiet" onClick={() => setFilterText("")}>
              {t.power.clearFilter}
            </Button>
          </div>
        ) : (
          <table className="data-table">
            <thead>
              <tr>
                <th>{t.power.colMetric}</th>
                <th>{t.power.colKind}</th>
                <th>{t.power.colStatus}</th>
                <th>{t.power.colValue}</th>
              </tr>
            </thead>
            <tbody>
              {tableRows.map((row) => (
                <tr key={row.kind}>
                  <td>{row.label}</td>
                  <td className="tabular">{row.kind}</td>
                  <td>{row.statusLabel}</td>
                  <td className="tabular">{row.formatted}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>

      <section className="section-block" aria-label={t.power.componentsHeading}>
        <h2 className="section-heading">{t.power.componentsHeading}</h2>
        {componentRows.length > 0 ? (
          <FactList rows={componentRows} />
        ) : (
          <p className="page-sub">{t.power.noComponents}</p>
        )}
      </section>

      <section className="section-block" aria-label={t.power.coverageHeading}>
        <h2 className="section-heading">{t.power.coverageHeading}</h2>
        <p className="page-sub" style={{ marginBottom: 14 }}>
          {t.power.coverageBody}
        </p>
        <div style={{ display: "flex", flexWrap: "wrap", gap: 10 }}>
          <a
            className="btn btn-quiet btn-sm"
            style={{ textDecoration: "none" }}
            href="https://checkcoverage.apple.com/"
            target={isDesktop ? undefined : "_blank"}
            rel={isDesktop ? undefined : "noreferrer"}
            onClick={(event) => {
              if (!isDesktop) return;
              event.preventDefault();
              void openAppleCoverage().catch(() => onToast(t.desktop.openLinkFailed, "danger"));
            }}
          >
            <LinkIcon size={14} />
            {t.power.openCoverage}
          </a>
        </div>
      </section>
    </div>
  );
}

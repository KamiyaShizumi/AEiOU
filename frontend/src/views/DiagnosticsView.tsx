// SPDX-License-Identifier: GPL-3.0-or-later

import { useMemo, useState } from "react";
import type {
  DeviceSnapshot,
  Measurement,
  MeasurementKind,
} from "../../../shared/frontend/contract.ts";
import { useBackendSnapshot } from "../backend/context.tsx";
import {
  buildSanitizedDiagnosticsPayload,
  findMeasurement,
  formatMeasurementValue,
} from "../backend/format.ts";
import { CopyIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useI18n } from "../i18n/context.tsx";

const POWER_PATH_PAIR: readonly MeasurementKind[] = [
  "usb_port_output_power_w",
  "usb_device_input_power_w",
];

const POWER_PROTOCOL_PAIR: readonly MeasurementKind[] = [
  "usb_pd_negotiated_limit_w",
  "battery_net_power_w",
];

type StatusFilter = "all" | Measurement["status"];

function statusBadgeClass(status: Measurement["status"] | "unavailable"): string {
  switch (status) {
    case "available":
      return "badge badge-ok";
    case "stale":
      return "badge badge-warn";
    case "unavailable":
      return "badge";
  }
}

export function DiagnosticsView({
  device,
  onToast,
}: {
  readonly device?: DeviceSnapshot;
  readonly onToast: (text: string) => void;
}) {
  const snapshot = useBackendSnapshot();
  const { t } = useI18n();
  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");

  const filteredMeasurements = useMemo(() => {
    if (!device) return [];
    const query = search.trim().toLowerCase();
    return device.measurements.filter((item) => {
      if (statusFilter !== "all" && item.status !== statusFilter) return false;
      if (!query) return true;
      const label = t.diagnostics.metrics[item.kind].label.toLowerCase();
      return item.kind.toLowerCase().includes(query) || label.includes(query);
    });
  }, [device, search, statusFilter, t]);

  const handleCopyJson = async () => {
    const payload = buildSanitizedDiagnosticsPayload(snapshot, device);
    try {
      await navigator.clipboard?.writeText(payload);
    } catch {
      // Ignore clipboard errors in headless jsdom
    }
    onToast(t.diagnostics.copiedJson);
  };

  const handleCopyRow = async (item: Measurement) => {
    const line = `${item.kind}: ${item.value === null ? "null" : item.value} (${item.status})`;
    try {
      await navigator.clipboard?.writeText(line);
    } catch {
      // Ignore clipboard errors in headless jsdom
    }
    onToast(t.diagnostics.copiedRow);
  };

  if (!device) {
    return (
      <div className="stage-inner">
        <div className="page-header">
          <div>
            <h1 className="page-title">{t.diagnostics.title}</h1>
            <p className="page-subtitle">{t.diagnostics.subtitle}</p>
          </div>
        </div>
        <div className="panel">
          <p style={{ margin: 0, color: "var(--ink-muted)" }}>{t.device.noDevicesTitle}</p>
        </div>
      </div>
    );
  }

  const renderMetricTile = (kind: MeasurementKind) => {
    const sample = findMeasurement(device, kind);
    const status = sample?.status ?? "unavailable";
    const meta = t.diagnostics.metrics[kind];
    const tileStateClass =
      status === "unavailable" ? "is-unavailable" : status === "stale" ? "is-stale" : "";

    return (
      <div
        key={kind}
        className={["metric-tile", tileStateClass].filter(Boolean).join(" ")}
        data-measurement-kind={kind}
      >
        <div className="metric-tile-top">
          <span className="metric-title">{meta.label}</span>
          <span className={statusBadgeClass(status)}>{t.diagnostics.statusLabels[status]}</span>
        </div>
        <div className="metric-reading-row">
          <span className="metric-reading tabular">{formatMeasurementValue(sample, t)}</span>
        </div>
        <div className="metric-note">{meta.note}</div>
      </div>
    );
  };

  const batterySample = findMeasurement(device, "battery_level_percent");
  const batteryPercent =
    batterySample && batterySample.status !== "unavailable"
      ? Math.max(0, Math.min(100, batterySample.value))
      : 0;
  const linkSample = findMeasurement(device, "usb_link_speed_mbps");

  return (
    <div className="stage-inner">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t.diagnostics.title}</h1>
          <p className="page-subtitle">{t.diagnostics.subtitle}</p>
        </div>
        <Button variant="secondary" onClick={handleCopyJson}>
          <CopyIcon size={15} />
          {t.diagnostics.copyJson}
        </Button>
      </div>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.diagnostics.powerMatrixTitle}</h2>
        </div>

        <p style={{ margin: "0 0 14px", fontSize: 12.5, color: "var(--ink-secondary)", lineHeight: 1.5 }}>
          {t.diagnostics.powerDisciplineNote}
        </p>

        <div className="power-planes-grid">
          <div className="power-plane-group">
            <h3 className="power-plane-title">{t.diagnostics.powerPathGroupTitle}</h3>
            <div className="power-pair">{POWER_PATH_PAIR.map(renderMetricTile)}</div>
          </div>

          <div className="power-plane-group">
            <h3 className="power-plane-title">{t.diagnostics.powerProtocolGroupTitle}</h3>
            <div className="power-pair">{POWER_PROTOCOL_PAIR.map(renderMetricTile)}</div>
          </div>
        </div>
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.diagnostics.batteryAndLinkTitle}</h2>
        </div>
        <div className="power-pair">
          <div
            className={["metric-tile", !batterySample || batterySample.status === "unavailable" ? "is-unavailable" : ""].filter(Boolean).join(" ")}
            data-measurement-kind="battery_level_percent"
          >
            <div className="metric-tile-top">
              <span className="metric-title">{t.diagnostics.metrics.battery_level_percent.label}</span>
              <span className={statusBadgeClass(batterySample?.status ?? "unavailable")}>
                {t.diagnostics.statusLabels[batterySample?.status ?? "unavailable"]}
              </span>
            </div>
            <div className="metric-reading tabular">{formatMeasurementValue(batterySample, t)}</div>
            <div className="battery-gauge" aria-hidden="true">
              <div className="battery-gauge-fill" style={{ width: `${batteryPercent}%` }} />
            </div>
            <div className="metric-note">{t.diagnostics.metrics.battery_level_percent.note}</div>
          </div>

          {renderMetricTile("usb_link_speed_mbps")}
        </div>
        {linkSample?.status === "stale" && (
          <div style={{ marginTop: 10, fontSize: 12, color: "var(--status-warn)" }}>
            {t.device.disconnectedBannerBody}
          </div>
        )}
      </section>

      <section className="panel">
        <div className="panel-header">
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <h2 className="panel-title">{t.diagnostics.rawInspectorTitle}</h2>
            {device.measurements.length > 0 && (
              <span className="badge tabular">
                {t.diagnostics.matchCount} {filteredMeasurements.length} / {device.measurements.length}
              </span>
            )}
          </div>
          <div style={{ display: "flex", gap: 10, alignItems: "center", flexWrap: "wrap" }}>
            <input
              type="text"
              className="text-input"
              style={{ width: 220 }}
              placeholder={t.diagnostics.searchPlaceholder}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <Select<StatusFilter>
              size="sm"
              ariaLabel={t.diagnostics.columns.status}
              value={statusFilter}
              options={[
                { value: "all", label: t.diagnostics.filterAll },
                { value: "available", label: t.diagnostics.statusLabels.available },
                { value: "stale", label: t.diagnostics.statusLabels.stale },
                { value: "unavailable", label: t.diagnostics.statusLabels.unavailable },
              ]}
              onChange={setStatusFilter}
            />
          </div>
        </div>

        {device.measurements.length === 0 ? (
          <p style={{ margin: 0, color: "var(--ink-muted)", fontSize: 13 }}>
            {t.diagnostics.noMeasurements}
          </p>
        ) : filteredMeasurements.length === 0 ? (
          <div style={{ padding: "24px 16px", textAlign: "center" }}>
            <p style={{ margin: "0 0 10px", color: "var(--ink-secondary)", fontSize: 13 }}>
              {t.diagnostics.emptyFilterTitle}
            </p>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setSearch("");
                setStatusFilter("all");
              }}
            >
              {t.diagnostics.resetFilters}
            </Button>
          </div>
        ) : (
          <div className="data-table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>{t.diagnostics.columns.label}</th>
                  <th>{t.diagnostics.columns.status}</th>
                  <th>{t.diagnostics.columns.rawValue}</th>
                  <th>{t.diagnostics.columns.parsed}</th>
                  <th>{t.diagnostics.columns.actions}</th>
                </tr>
              </thead>
              <tbody>
                {filteredMeasurements.map((item) => (
                  <tr key={item.kind}>
                    <td>
                      <div style={{ fontWeight: 550 }}>{t.diagnostics.metrics[item.kind].label}</div>
                      <div className="mono" style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                        {item.kind}
                      </div>
                    </td>
                    <td>
                      <span className={statusBadgeClass(item.status)}>
                        {t.diagnostics.statusLabels[item.status]}
                      </span>
                    </td>
                    <td className="mono tabular">{item.value === null ? "null" : String(item.value)}</td>
                    <td className="tabular">{formatMeasurementValue(item, t)}</td>
                    <td>
                      <Button variant="subtle" size="sm" onClick={() => handleCopyRow(item)}>
                        {t.diagnostics.copyRow}
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}

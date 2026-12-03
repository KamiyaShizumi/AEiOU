// SPDX-License-Identifier: GPL-3.0-or-later

import type {
  BackendErrorCode,
  BackupMode,
  BackupTask,
  DeviceSnapshot,
} from "../../../shared/frontend/contract.ts";
import { useBackendActions, useBackendSnapshot } from "../backend/context.tsx";
import { findMeasurement, formatBytes, formatMeasurementValue } from "../backend/format.ts";
import {
  AlertIcon,
  BackupIcon,
  BoltIcon,
  DeviceIcon,
  ShieldIcon,
  TabletIcon,
} from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useI18n } from "../i18n/context.tsx";

const ACTIVE_STATES = new Set(["preparing", "transferring", "committing", "verifying"]);

export function OverviewView({
  device,
  discoveryMessage,
  native,
  onNavigate,
  onNotifyError,
}: {
  readonly device?: DeviceSnapshot;
  readonly discoveryMessage?: string;
  readonly native?: boolean;
  readonly onNavigate: (tab: "diagnostics" | "backups") => void;
  readonly onNotifyError: (code: BackendErrorCode) => void;
}) {
  const snapshot = useBackendSnapshot();
  const { startBackup } = useBackendActions();
  const { t } = useI18n();

  if (!device) {
    return (
      <div className="stage-inner">
        <div className="page-header">
          <div>
            <h1 className="page-title">{t.overview.title}</h1>
            <p className="page-subtitle">{t.overview.subtitle}</p>
          </div>
        </div>
        <div className="panel" style={{ textAlign: "center", padding: "48px 24px" }}>
          <div
            style={{
              display: "inline-flex",
              padding: 14,
              borderRadius: "50%",
              background: "var(--accent-aqua-soft)",
              color: "var(--accent-aqua)",
              marginBottom: 14,
            }}
          >
            <DeviceIcon size={28} />
          </div>
          <h2 style={{ margin: "0 0 8px", fontSize: 17 }}>{discoveryMessage ?? t.device.noDevicesTitle}</h2>
          <p style={{ margin: "0 auto", maxWidth: 460, color: "var(--ink-secondary)", lineHeight: 1.6 }}>
            {native ? t.desktop.connectHelp : t.device.noDevicesBody}
          </p>
        </div>
      </div>
    );
  }

  const deviceTasks = snapshot.backups.filter((task) => task.deviceId === device.id);
  const latestTask: BackupTask | undefined = deviceTasks[deviceTasks.length - 1];
  const hasActiveTask = (native ? snapshot.backups : deviceTasks).some((task) => ACTIVE_STATES.has(task.state));

  const canFull = device.backupModes.includes("full") && !hasActiveTask;
  const canIncremental = device.backupModes.includes("incremental") && !hasActiveTask;

  const disabledReason =
    device.connection === "disconnected"
      ? t.device.disabledReason.disconnected
      : device.trust === "locked"
        ? t.backups.errors.device_locked
        : device.trust !== "trusted"
        ? t.device.disabledReason.trustRequired
        : hasActiveTask
          ? t.device.disabledReason.taskInProgress
          : device.backupModes.length === 0 ? t.backups.errors.operation_unavailable
            : native && !canIncremental ? t.backups.errors.backup_base_missing : null;

  const triggerBackup = async (mode: BackupMode) => {
    const result = await startBackup({ deviceId: device.id, mode });
    if (!result.ok) {
      onNotifyError(result.error);
    } else {
      onNavigate("backups");
    }
  };

  const heroTone =
    device.connection === "disconnected"
      ? "is-danger"
      : device.trust === "trusted"
        ? "is-trusted"
        : "is-warn";

  const trustBadgeClass =
    device.trust === "trusted"
      ? "badge badge-ok"
      : device.trust === "trust_required"
        ? "badge badge-warn"
        : "badge";

  const connBadgeClass =
    device.connection === "connected" ? "badge badge-ok" : "badge badge-danger";

  const isTablet = device.id.includes("tablet") || device.model?.includes("iPad");
  const HeroIcon = isTablet ? TabletIcon : DeviceIcon;

  return (
    <div className="stage-inner">
      <section className={`panel device-hero ${heroTone}`}>
        <div className="device-hero-top">
          <div className="device-hero-identity">
            <span className="device-hero-icon">
              <HeroIcon size={24} />
            </span>
            <div style={{ minWidth: 0 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                <h1 className="page-title">{device.model ?? t.device.unknownModel}</h1>
                <span className={connBadgeClass}>{t.device.connection[device.connection]}</span>
                <span className={trustBadgeClass}>{t.device.trust[device.trust]}</span>
              </div>
              <p className="page-subtitle">
                {device.osVersion ? `${t.device.osPrefix} ${device.osVersion}` : t.device.osUnavailable}
              </p>
            </div>
          </div>

          <div className="device-hero-actions">
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <Button variant="primary" disabled={!canFull} onClick={() => triggerBackup("full")}>
                <BackupIcon size={15} />
                {t.overview.startFullBackup}
              </Button>
              <Button
                variant="secondary"
                disabled={!canIncremental}
                onClick={() => triggerBackup("incremental")}
              >
                {t.overview.startIncrementalBackup}
              </Button>
            </div>
            {disabledReason && <div className="action-hint">{disabledReason}</div>}
          </div>
        </div>
      </section>

      {device.trust === "trust_required" && device.connection === "connected" && (
        <div className="banner banner-warn" role="status">
          <ShieldIcon size={20} style={{ color: "var(--status-warn)", flexShrink: 0, marginTop: 2 }} />
          <div>
            <div style={{ fontWeight: 650 }}>{t.device.trustPromptTitle}</div>
            <div style={{ fontSize: 13, color: "var(--ink-secondary)", marginTop: 3 }}>
              {native ? t.desktop.trustHelp : t.device.trustPromptBody}
            </div>
          </div>
        </div>
      )}

      {device.connection === "disconnected" && (
        <div className="banner banner-danger" role="status">
          <AlertIcon size={20} style={{ color: "var(--status-danger)", flexShrink: 0, marginTop: 2 }} />
          <div>
            <div style={{ fontWeight: 650 }}>{t.device.disconnectedBannerTitle}</div>
            <div style={{ fontSize: 13, color: "var(--ink-secondary)", marginTop: 3 }}>
              {t.device.disconnectedBannerBody}
            </div>
          </div>
        </div>
      )}

      <div className="overview-grid">
        <section className="panel">
          <div className="panel-header">
            <h2 className="panel-title" style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
              <BoltIcon size={16} />
              {t.overview.powerQuickTitle}
            </h2>
            <Button variant="subtle" size="sm" onClick={() => onNavigate("diagnostics")}>
              {t.overview.openDiagnostics}
            </Button>
          </div>
          <div className="telemetry-well">
            {(
              [
                "battery_level_percent",
                "usb_pd_negotiated_limit_w",
                "battery_net_power_w",
                "usb_link_speed_mbps",
              ] as const
            ).map((kind) => {
              const m = findMeasurement(device, kind);
              return (
                <div key={kind} className="telemetry-cell">
                  <span className="telemetry-label">{t.diagnostics.metrics[kind].label}</span>
                  <span className="telemetry-value tabular">{formatMeasurementValue(m, t)}</span>
                </div>
              );
            })}
          </div>
        </section>

        <div style={{ display: "flex", flexDirection: "column", gap: 18 }}>
          <section className="panel">
            <div className="panel-header">
              <h2 className="panel-title">{t.overview.deviceSummaryTitle}</h2>
            </div>
            <div className="spec-list" style={{ gridTemplateColumns: "1fr" }}>
              <div className="spec-item" style={{ paddingRight: 0 }}>
                <span className="spec-label">{t.device.idLabel}</span>
                <span className="spec-value mono">{device.id}</span>
              </div>
              <div className="spec-item" style={{ paddingRight: 0 }}>
                <span className="spec-label">{t.device.connectionLabel}</span>
                <span className="spec-value">{t.device.connection[device.connection]}</span>
              </div>
              <div className="spec-item" style={{ paddingRight: 0 }}>
                <span className="spec-label">{t.device.trustLabel}</span>
                <span className="spec-value">{t.device.trust[device.trust]}</span>
              </div>
              <div className="spec-item" style={{ paddingRight: 0 }}>
                <span className="spec-label">{t.device.backupCapabilitiesLabel}</span>
                <span className="spec-value">
                  {device.backupModes.length > 0
                    ? device.backupModes.map((m) => t.backups.modeLabels[m]).join(" / ")
                    : t.device.noCapabilities}
                </span>
              </div>
            </div>
          </section>

          <section className="panel">
            <div className="panel-header" style={{ flexWrap: "nowrap" }}>
              <h2 className="panel-title">{t.overview.latestBackupTitle}</h2>
              <Button variant="subtle" size="sm" onClick={() => onNavigate("backups")}>
                {t.overview.openBackups}
              </Button>
            </div>
            {latestTask ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <span className="mono" style={{ fontSize: 13, fontWeight: 650 }}>{latestTask.id}</span>
                  <span className="badge badge-aqua">{t.backups.modeLabels[latestTask.mode]}</span>
                  <span className="badge">{t.backups.stateLabels[latestTask.state]}</span>
                </div>
                <div className="tabular" style={{ fontSize: 13, color: "var(--ink-secondary)" }}>
                  {t.backups.bytesTransferred}: {formatBytes(latestTask.bytesTransferred)}
                  {latestTask.totalBytes !== null
                    ? ` / ${formatBytes(latestTask.totalBytes)}`
                    : ` (${t.backups.totalUnknown})`}
                </div>
              </div>
            ) : (
              <p style={{ margin: 0, color: "var(--ink-muted)", fontSize: 13 }}>{t.overview.noBackupYet}</p>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import aeiouIconUrl from "../../../art/icons/AEiOU.png";
import type { BackupTask, DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { findMeasurement } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import {
  BackupIcon,
  DeviceIcon,
  InfoIcon,
  LinkIcon,
  PowerIcon,
  RefreshIcon,
  SettingsIcon,
  TabletIcon,
} from "../ui/Icon.tsx";

export type PageId = "overview" | "power" | "backups" | "photos" | "deviceFiles" | "apps" | "settings" | "about" | "connection" | "toolbox";

const ACTIVE_TASK_STATES = new Set(["preparing", "transferring", "committing", "verifying"]);

export function DeviceRail({
  devices,
  backups,
  selectedDeviceId,
  onSelectDevice,
  activePage,
  onNavigate,
  onRefreshDevices,
  refreshingDevices,
  emptyLabel,
  photoPreview,
  desktop,
  installedApps,
  deviceFiles,
}: {
  readonly devices: readonly DeviceSnapshot[];
  readonly backups: readonly BackupTask[];
  readonly selectedDeviceId: string | null;
  readonly onSelectDevice: (id: string) => void;
  readonly activePage: PageId;
  readonly onNavigate: (page: PageId) => void;
  readonly onRefreshDevices?: () => void;
  readonly refreshingDevices?: boolean;
  readonly emptyLabel?: string;
  readonly photoPreview: boolean;
  readonly desktop?: boolean;
  readonly installedApps?: boolean;
  readonly deviceFiles?: boolean;
}) {
  const { t, locale } = useI18n();
  const workflows = workflowCopy(locale);
  const activeTaskCount = backups.filter((task) => ACTIVE_TASK_STATES.has(task.state)).length;

  const topNav: readonly { id: PageId; label: string; icon: typeof DeviceIcon; badge?: number }[] = [
    { id: "overview", label: t.nav.overview, icon: DeviceIcon },
    { id: "photos", label: photoPreview ? t.photos.title : t.photos.deviceTitle, icon: BackupIcon },
    ...(deviceFiles ? [{ id: "deviceFiles" as const, label: workflows.deviceFiles.title, icon: BackupIcon }] : []),
    ...(installedApps ? [{ id: "apps" as const, label: workflows.apps.title, icon: InfoIcon }] : []),
    { id: "power", label: t.nav.power, icon: PowerIcon },
    {
      id: "backups",
      label: t.nav.backups,
      icon: BackupIcon,
      badge: activeTaskCount > 0 ? activeTaskCount : undefined,
    },
    ...(desktop ? [
      { id: "connection" as const, label: workflows.connection, icon: LinkIcon },
      { id: "toolbox" as const, label: workflows.tools, icon: SettingsIcon },
    ] : []),
  ];

  const bottomNav: readonly { id: PageId; label: string; icon: typeof SettingsIcon }[] = [
    { id: "settings", label: t.nav.settings, icon: SettingsIcon },
    { id: "about", label: t.nav.about, icon: InfoIcon },
  ];

  return (
    <aside className="shell-rail" aria-label={t.nav.devices}>
      <div className="rail-top">
        <div className="rail-brand">
          <img src={aeiouIconUrl} alt="" className="rail-logo" />
          <span className="rail-title">{t.app.name}</span>
        </div>

        <div>
          <div className="rail-group-label">{t.nav.devices}</div>
          <div className="rail-devices">
            {devices.length === 0 ? (
              <div className="rail-empty">{emptyLabel ?? t.overview.emptyTitle}</div>
            ) : (
              devices.map((device) => {
                const selected = device.id === selectedDeviceId;
                const isTablet = device.id.includes("tablet") || device.model?.includes("iPad");
                const Icon = isTablet ? TabletIcon : DeviceIcon;
                const battery = findMeasurement(device, "battery_level_percent");
                const label = device.model ?? t.device.unknownModel;
                const dotClass =
                  device.connection === "disconnected"
                    ? "is-disconnected"
                    : device.trust === "trusted"
                      ? "is-trusted"
                      : "is-pending";

                return (
                  <button
                    key={device.id}
                    type="button"
                    aria-label={label}
                    aria-pressed={selected}
                    data-tooltip={label}
                    className={`rail-device-btn${selected ? " is-selected" : ""}`}
                    onClick={() => onSelectDevice(device.id)}
                  >
                    <span className={`rail-dot ${dotClass}`} aria-hidden="true" />
                    <Icon size={16} />
                    <span className="rail-device-name">{label}</span>
                    {battery && battery.status !== "unavailable" && (
                      <span className="rail-device-battery tabular">{battery.value}%</span>
                    )}
                  </button>
                );
              })
            )}
          </div>
          {onRefreshDevices && (
            <div className="rail-refresh">
              <Button
                variant="quiet"
                size="sm"
                disabled={refreshingDevices}
                aria-label={refreshingDevices ? t.desktop.refreshing : t.desktop.refresh}
                onClick={onRefreshDevices}
              >
                <RefreshIcon size={14} />
                <span className="rail-nav-label">
                  {refreshingDevices ? t.desktop.refreshing : t.desktop.refresh}
                </span>
              </Button>
            </div>
          )}
        </div>

        <div className="rail-divider" />

        <nav className="rail-nav" aria-label={t.nav.overview}>
          {topNav.map((item) => {
            const Icon = item.icon;
            const selected = activePage === item.id;
            return (
              <button
                key={item.id}
                type="button"
                aria-label={item.label}
                aria-current={selected ? "page" : undefined}
                data-tooltip={item.label}
                className={`rail-nav-btn${selected ? " is-selected" : ""}`}
                onClick={() => onNavigate(item.id)}
              >
                <Icon size={16} />
                <span className="rail-nav-label">{item.label}</span>
                {item.badge !== undefined && (
                  <span className="rail-badge tabular">{item.badge}</span>
                )}
              </button>
            );
          })}
        </nav>
      </div>

      <nav className="rail-nav-bottom" aria-label={t.nav.settings}>
        {bottomNav.map((item) => {
          const Icon = item.icon;
          const selected = activePage === item.id;
          return (
            <button
              key={item.id}
              type="button"
              aria-label={item.label}
              aria-current={selected ? "page" : undefined}
              data-tooltip={item.label}
              className={`rail-nav-btn${selected ? " is-selected" : ""}`}
              onClick={() => onNavigate(item.id)}
            >
              <Icon size={16} />
              <span className="rail-nav-label">{item.label}</span>
            </button>
          );
        })}
      </nav>
    </aside>
  );
}

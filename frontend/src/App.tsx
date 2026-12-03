// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import aeiouIconUrl from "../../art/icons/AEiOU.png";
import type { AeiouBackend, BackendErrorCode } from "../../shared/frontend/contract.ts";
import {
  BackendProvider,
  useBackendSnapshot,
  useSimulationController,
  type SimulationController,
} from "./backend/context.tsx";
import { findMeasurement } from "./backend/format.ts";
import type { DesktopState } from "./backend/desktop.ts";
import {
  BackupIcon,
  BoltIcon,
  ChevronDownIcon,
  DeviceIcon,
  InfoIcon,
  SlidersIcon,
  TabletIcon,
} from "./components/Icons.tsx";
import { SimulationHarness } from "./components/SimulationHarness.tsx";
import { Button } from "./components/ui/Button.tsx";
import { SegmentedControl } from "./components/ui/SegmentedControl.tsx";
import { Select } from "./components/ui/Select.tsx";
import { ToastRegion, type ToastMessage } from "./components/ui/Toast.tsx";
import { I18nProvider, useI18n } from "./i18n/context.tsx";
import type { Locale } from "./i18n/messages.ts";
import { ThemeProvider, useTheme, type ThemePreference } from "./theme/context.tsx";
import { AboutView } from "./views/AboutView.tsx";
import { BackupsView } from "./views/BackupsView.tsx";
import { DiagnosticsView } from "./views/DiagnosticsView.tsx";
import { OverviewView } from "./views/OverviewView.tsx";
import { SettingsView } from "./views/SettingsView.tsx";

export type WorkspaceTab = "overview" | "diagnostics" | "backups" | "settings" | "about";

const ACTIVE_TASK_STATES = new Set(["preparing", "transferring", "committing", "verifying"]);

interface DesktopProps {
  readonly desktop?: DesktopState;
  readonly onRefreshDevices?: () => void;
  readonly refreshingDevices?: boolean;
}

function AppShell({ desktop, onRefreshDevices, refreshingDevices }: DesktopProps) {
  const snapshot = useBackendSnapshot();
  const simulation = useSimulationController();
  const { locale, setLocale, t } = useI18n();
  const { theme, setTheme } = useTheme();
  const [activeTab, setActiveTab] = useState<WorkspaceTab>("overview");
  const [selectedDeviceId, setSelectedDeviceId] = useState<string | null>(
    () => snapshot.devices[0]?.id ?? null,
  );
  const [backupDir, setBackupDir] = useState("AEiOU/data/backups");
  const [simOpen, setSimOpen] = useState(true);
  const [toasts, setToasts] = useState<ToastMessage[]>([]);
  const nextToastId = useRef(1);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const pushToast = useCallback((text: string, tone: "info" | "danger" = "info") => {
    const id = nextToastId.current++;
    setToasts((prev) => [...prev, { id, text, tone }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 3400);
  }, []);

  const handleNotifyError = useCallback(
    (code: BackendErrorCode) => {
      pushToast(t.backups.errors[code], "danger");
    },
    [pushToast, t],
  );

  useEffect(() => {
    if (snapshot.devices.length === 0) {
      setSelectedDeviceId(null);
      return;
    }
    if (!selectedDeviceId || !snapshot.devices.some((d) => d.id === selectedDeviceId)) {
      setSelectedDeviceId(snapshot.devices[0].id);
    }
  }, [snapshot.devices, selectedDeviceId]);

  const selectedDevice = useMemo(
    () => snapshot.devices.find((d) => d.id === selectedDeviceId),
    [snapshot.devices, selectedDeviceId],
  );

  const activeTaskCount = snapshot.backups.filter((task) =>
    ACTIVE_TASK_STATES.has(task.state),
  ).length;
  const connectedCount = snapshot.devices.filter(device => device.connection === "connected").length;

  const navItems: readonly {
    id: WorkspaceTab;
    label: string;
    icon: typeof DeviceIcon;
    badge?: number;
  }[] = [
    { id: "overview", label: t.nav.overview, icon: DeviceIcon },
    { id: "diagnostics", label: t.nav.diagnostics, icon: BoltIcon },
    {
      id: "backups",
      label: t.nav.backups,
      icon: BackupIcon,
      badge: activeTaskCount > 0 ? activeTaskCount : undefined,
    },
    { id: "settings", label: t.nav.settings, icon: SlidersIcon },
    { id: "about", label: t.nav.about, icon: InfoIcon },
  ];

  const hasSimControls = snapshot.source === "simulated" && Boolean(simulation);
  const discovery = desktop?.phase === "ready" ? desktop.connection : null;
  const desktopTitle = desktop && desktop.phase !== "ready" ? t.desktop.status[desktop.phase]
    : discovery && discovery !== "ready" ? t.desktop.connection[discovery] : null;
  const nativeBackupPath = desktop?.phase === "ready" ? desktop.info.backupDir : undefined;

  return (
    <div className="app-shell">
      <a href="#main-stage" className="skip-link">
        {t.app.skipToMain}
      </a>

      <header className="topbar">
        <div className="topbar-brand">
          <img src={aeiouIconUrl} alt="" className="topbar-logo" />
          <span className="topbar-title">AEiOU</span>
          {hasSimControls ? (
            <button
              type="button"
              className="badge badge-sim badge-toggle"
              aria-expanded={simOpen}
              aria-label={t.app.toggleSimulation}
              onClick={() => setSimOpen((prev) => !prev)}
            >
              <span>{t.app.sourceSimulated}</span>
              <ChevronDownIcon
                size={12}
                style={{
                  transform: simOpen ? "rotate(180deg)" : "rotate(0deg)",
                  transition: "transform 140ms ease",
                }}
              />
            </button>
          ) : (
            <span className={snapshot.source === "simulated" ? "badge badge-sim" : "badge badge-ok"}>
              {snapshot.source === "simulated" ? t.app.sourceSimulated : t.app.sourceNative}
            </span>
          )}
          <span className="badge badge-ok">{t.app.offlineBadge}</span>
        </div>

        <div className="topbar-controls">
          <SegmentedControl<Locale>
            ariaLabel={t.settings.languageLabel}
            value={locale}
            options={[
              { value: "zh-CN", label: "中文" },
              { value: "en", label: "EN" },
            ]}
            onChange={setLocale}
          />
          <Select<ThemePreference>
            size="sm"
            ariaLabel={t.settings.themeLabel}
            value={theme}
            options={[
              { value: "light", label: t.settings.themes.light },
              { value: "dark", label: t.settings.themes.dark },
              { value: "system", label: t.settings.themes.system },
            ]}
            onChange={setTheme}
          />
        </div>
      </header>

      <SimulationHarness open={simOpen} selectedDevice={selectedDevice} />

      <div className="workspace">
        <aside className="left-rail" aria-label={t.nav.workspaceSection}>
          <div>
            <h2 className="rail-section-title">{t.nav.devicesSection}</h2>
            <div className="device-list">
              {snapshot.devices.length === 0 ? (
                <div className="rail-empty">{desktopTitle ?? t.device.noDevicesTitle}</div>
              ) : (
                snapshot.devices.map((device) => {
                  const selected = device.id === selectedDeviceId;
                  const isTablet = device.id.includes("tablet") || device.model?.includes("iPad");
                  const Icon = isTablet ? TabletIcon : DeviceIcon;
                  const battery = findMeasurement(device, "battery_level_percent");
                  const deviceActiveBackup = snapshot.backups.some(
                    (task) => task.deviceId === device.id && ACTIVE_TASK_STATES.has(task.state),
                  );
                  const dotColor =
                    device.connection === "disconnected"
                      ? "var(--status-danger)"
                      : device.trust === "trusted"
                        ? "var(--status-ok)"
                        : "var(--status-warn)";
                  return (
                    <button
                      key={device.id}
                      type="button"
                      aria-pressed={selected}
                      className={["device-item", selected ? "is-selected" : ""].filter(Boolean).join(" ")}
                      onClick={() => setSelectedDeviceId(device.id)}
                    >
                      <span className="device-item-icon">
                        <Icon size={17} />
                      </span>
                      <span className="device-item-meta">
                        <div className="device-item-name-row">
                          <span className="device-item-name">
                            {device.model ?? t.device.unknownModel}
                          </span>
                          {battery && battery.status !== "unavailable" && (
                            <span className="device-battery-pill tabular">{battery.value}%</span>
                          )}
                        </div>
                        <div className="device-item-sub">
                          <span
                            style={{
                              width: 7,
                              height: 7,
                              borderRadius: "50%",
                              background: dotColor,
                              display: "inline-block",
                              flexShrink: 0,
                            }}
                          />
                          <span>
                            {device.connection === "disconnected"
                              ? t.device.connection.disconnected
                              : t.device.trust[device.trust]}
                          </span>
                          {deviceActiveBackup && (
                            <span className="badge badge-aqua" style={{ height: 18, padding: "0 6px", fontSize: 10.5 }}>
                              {t.device.activeTaskBadge}
                            </span>
                          )}
                        </div>
                      </span>
                    </button>
                  );
                })
              )}
            </div>
            {onRefreshDevices && (
              <Button variant="subtle" size="sm" disabled={refreshingDevices} onClick={onRefreshDevices}>
                {refreshingDevices ? t.desktop.refreshing : t.desktop.refresh}
              </Button>
            )}
          </div>

          <nav aria-label={t.nav.workspaceSection}>
            <h2 className="rail-section-title">{t.nav.workspaceSection}</h2>
            <div className="nav-list">
              {navItems.map((item) => {
                const Icon = item.icon;
                const selected = activeTab === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    aria-current={selected ? "page" : undefined}
                    className={["nav-item", selected ? "is-selected" : ""].filter(Boolean).join(" ")}
                    onClick={() => setActiveTab(item.id)}
                  >
                    <Icon size={16} />
                    <span style={{ flex: 1 }}>{item.label}</span>
                    {item.badge !== undefined && (
                      <span className="badge badge-aqua tabular" style={{ height: 18, padding: "0 6px", fontSize: 11 }}>
                        {item.badge}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </nav>
        </aside>

        <main id="main-stage" className="main-stage" tabIndex={-1}>
          {activeTab === "overview" && (
            <OverviewView
              device={selectedDevice}
              discoveryMessage={desktopTitle ?? undefined}
              native={!!desktop}
              onNavigate={setActiveTab}
              onNotifyError={handleNotifyError}
            />
          )}
          {activeTab === "diagnostics" && (
            <DiagnosticsView device={selectedDevice} onToast={pushToast} />
          )}
          {activeTab === "backups" && (
            <BackupsView
              device={selectedDevice}
              backupDir={desktop ? nativeBackupPath ?? t.desktop.status.loading : backupDir}
              onChangeBackupDir={desktop ? undefined : setBackupDir}
            />
          )}
          {activeTab === "settings" && (
            <SettingsView
              desktop={desktop}
              backupDir={backupDir}
              onChangeBackupDir={setBackupDir}
              onToast={pushToast}
            />
          )}
          {activeTab === "about" && <AboutView onToast={pushToast} desktop={desktop} />}
        </main>
      </div>

      <footer className="statusbar">
        <div className="statusbar-group">
          {!desktop && <span>
            {t.app.statusContract}: <span className="mono">{snapshot.contractVersion}</span>
          </span>}
          {desktopTitle && <span role="status">{desktopTitle}</span>}
          {(!desktop || discovery === "ready") && <span className="tabular">
            {t.app.statusDevices}: {connectedCount}
          </span>}
          <span className="tabular">
            {t.app.statusActiveTasks}: {activeTaskCount}
          </span>
        </div>
        <div className="statusbar-group">
          <span className="mono tabular">
            {__AEIOU_BUILD_INFO__.version} ({__AEIOU_BUILD_INFO__.utcIsoWeek})
          </span>
        </div>
      </footer>

      <ToastRegion toasts={toasts} onDismiss={dismissToast} />
    </div>
  );
}

export function App({
  backend,
  simulation,
  desktop,
  onRefreshDevices,
  refreshingDevices,
  initialLocale,
  initialTheme,
}: {
  readonly backend: AeiouBackend;
  readonly simulation?: SimulationController;
  readonly initialLocale?: Locale;
  readonly initialTheme?: ThemePreference;
} & DesktopProps) {
  return (
    <ThemeProvider initialTheme={initialTheme}>
      <I18nProvider initialLocale={initialLocale}>
        <BackendProvider backend={backend} simulation={simulation}>
          <AppShell desktop={desktop} onRefreshDevices={onRefreshDevices} refreshingDevices={refreshingDevices} />
        </BackendProvider>
      </I18nProvider>
    </ThemeProvider>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { BackendErrorCode } from "../../../shared/frontend/contract.ts";
import { useBackendSnapshot, useSimulationController } from "../backend/context.tsx";
import type { DesktopState } from "../backend/desktop.ts";
import { useDeviceDetails } from "../hooks/useDeviceDetails.ts";
import { useI18n } from "../i18n/context.tsx";
import { AboutPage } from "../pages/AboutPage.tsx";
import { BackupsPage } from "../pages/BackupsPage.tsx";
import { OverviewPage } from "../pages/OverviewPage.tsx";
import { DevicePhotoPage } from "../pages/DevicePhotoPage.tsx";
import { BackupAlbums } from "../pages/BackupAlbums.tsx";
import { DeviceFilesPage } from "../pages/DeviceFilesPage.tsx";
import { InstalledAppsPage } from "../pages/InstalledAppsPage.tsx";
import { PhotoPreviewPage } from "../pages/PhotoPreviewPage.tsx";
import { PowerPage } from "../pages/PowerPage.tsx";
import { SettingsPage } from "../pages/SettingsPage.tsx";
import { ConnectionPage, ToolboxPage } from "../pages/WorkflowPages.tsx";
import { ToastRegion, type ToastItem } from "../ui/Toast.tsx";
import { DeviceRail, type PageId } from "./DeviceRail.tsx";
import { SimulationBar } from "./SimulationBar.tsx";
import { StatusFooter } from "./StatusFooter.tsx";

const ACTIVE_TASK_STATES = new Set(["preparing", "transferring", "committing", "verifying"]);

export interface DesktopShellProps {
  readonly desktop?: DesktopState;
  readonly onRefreshDevices?: () => void;
  readonly refreshingDevices?: boolean;
}

export function Shell({ desktop, onRefreshDevices, refreshingDevices }: DesktopShellProps) {
  const snapshot = useBackendSnapshot();
  const simulation = useSimulationController();
  const { t } = useI18n();
  const [activePage, setActivePage] = useState<PageId>("overview");
  const mediaAudit = desktop?.phase === "ready" && desktop.info.mediaAudit === true;
  const appsAudit = desktop?.phase === "ready" && desktop.info.appsAudit === true;
  const installedApps = desktop?.phase === "ready" && (!desktop.info.photoPreview || appsAudit);
  const filesAudit = desktop?.phase === "ready" && desktop.info.filesAudit === true;
  const deviceFiles = desktop?.phase === "ready" && (!desktop.info.photoPreview || filesAudit);
  const photoPreview = desktop?.phase === "ready" && desktop.info.photoPreview === true && !mediaAudit && !desktop.info.workflowAudit;
  useEffect(() => {
    if (photoPreview || mediaAudit) setActivePage("photos");
  }, [photoPreview, mediaAudit]);
  const [selectedDeviceId, setSelectedDeviceId] = useState<string | null>(
    () => snapshot.devices[0]?.id ?? null,
  );
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const nextToastId = useRef(1);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const pushToast = useCallback((text: string, tone: "info" | "danger" = "info") => {
    const id = nextToastId.current++;
    setToasts((prev) => [...prev, { id, text, tone }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 3600);
  }, []);

  const notifyError = useCallback(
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

  const detailsState = useDeviceDetails(selectedDevice);

  const activeTaskCount = snapshot.backups.filter((task) =>
    ACTIVE_TASK_STATES.has(task.state),
  ).length;
  const connectedCount = snapshot.devices.filter((d) => d.connection === "connected").length;

  const discoveryIssue =
    desktop && desktop.phase !== "ready"
      ? t.desktop.status[desktop.phase]
      : desktop?.phase === "ready" && desktop.connection !== "ready"
        ? t.desktop.connection[desktop.connection]
        : undefined;

  const showSimulationBar = snapshot.source === "simulated" && Boolean(simulation);
  const backupDir =
    desktop?.phase === "ready"
      ? desktop.info.backupDir
      : desktop
        ? t.desktop.status[desktop.phase]
        : "AEiOU/data/backups";

  return (
    <div className="shell">
      <a href="#main-content" className="skip-link">
        {t.app.skipToMain}
      </a>

      <DeviceRail
        devices={snapshot.devices}
        backups={snapshot.backups}
        selectedDeviceId={selectedDeviceId}
        onSelectDevice={setSelectedDeviceId}
        activePage={activePage}
        onNavigate={setActivePage}
        onRefreshDevices={onRefreshDevices}
        refreshingDevices={refreshingDevices}
        emptyLabel={discoveryIssue}
        photoPreview={photoPreview}
        desktop={Boolean(desktop)}
        installedApps={installedApps}
        deviceFiles={deviceFiles}
      />

      <main id="main-content" className="shell-main" tabIndex={-1}>
        <div className="page-container">
          {showSimulationBar && simulation && (
            <SimulationBar simulation={simulation} selectedDevice={selectedDevice} />
          )}

          {activePage === "overview" && (
            <OverviewPage
              device={selectedDevice}
              detailsState={detailsState}
              discoveryIssue={discoveryIssue}
              onRefreshDevices={onRefreshDevices}
              refreshingDevices={refreshingDevices}
              onNavigate={setActivePage}
              onToast={pushToast}
            />
          )}
          {activePage === "power" && (
            <PowerPage
              device={selectedDevice}
              detailsState={detailsState}
              isDesktop={Boolean(desktop)}
              discoveryIssue={discoveryIssue}
              synthetic={desktop?.phase === "ready" && desktop.info.workflowAudit === true}
              onToast={pushToast}
            />
          )}
          {activePage === "apps" && installedApps && desktop?.phase === "ready" && (
            <InstalledAppsPage
              key={JSON.stringify([selectedDevice?.id, selectedDevice?.connection, selectedDevice?.trust, desktop.connection])}
              device={selectedDevice}
              connection={desktop.connection}
              synthetic={appsAudit}
            />
          )}
          {activePage === "deviceFiles" && deviceFiles && desktop?.phase === "ready" && (
            <DeviceFilesPage
              key={JSON.stringify([selectedDevice?.id, selectedDevice?.connection, selectedDevice?.trust, desktop.connection])}
              device={selectedDevice}
              connection={desktop.connection}
              synthetic={filesAudit}
            />
          )}
          {activePage === "connection" && desktop && (
            <ConnectionPage desktop={desktop} device={selectedDevice} count={connectedCount}
              onRefresh={onRefreshDevices} refreshing={refreshingDevices} />
          )}
          {activePage === "toolbox" && desktop && <ToolboxPage />}
          {activePage === "backups" && (
            <BackupsPage
              device={selectedDevice}
              backupDir={backupDir}
              isDesktop={desktop?.phase === "ready"}
              onNotifyError={notifyError}
              onToast={pushToast}
            />
          )}
          {activePage === "settings" && (
            <SettingsPage desktop={desktop} onToast={pushToast} />
          )}
          {activePage === "about" && (
            <AboutPage
              desktop={desktop}
              selectedDevice={selectedDevice}
              detailsState={detailsState}
              onToast={pushToast}
            />
          )}
          {photoPreview && (
            <div hidden={activePage !== "photos"}>
              <PhotoPreviewPage />
            </div>
          )}
          {!photoPreview && activePage === "photos" && (
            <>
              <DevicePhotoPage
                key={selectedDevice ? `${selectedDevice.id}/${selectedDevice.connection}/${selectedDevice.trust}` : ""}
                device={selectedDevice}
                isDesktop={desktop?.phase === "ready"}
                synthetic={mediaAudit}
              />
              {desktop?.phase === "ready" && (!desktop.info.photoPreview || desktop.info.workflowAudit) && <BackupAlbums />}
            </>
          )}
        </div>
      </main>

      <StatusFooter
        desktop={desktop}
        contractVersion={snapshot.contractVersion}
        connectedCount={connectedCount}
        activeTaskCount={activeTaskCount}
      />

      <ToastRegion toasts={toasts} closeLabel={t.app.close} onDismiss={dismissToast} />
    </div>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from "react";
import { App } from "./App.tsx";
import { createDesktopBackend, finishDesktopSmoke, readDesktopStatus, readDeviceDetails, type DesktopState } from "./backend/desktop.ts";
import { exportPreviewPhotos, listDevicePhotos, listPreviewPhotos } from "./backend/photoPreview.ts";

export function DesktopAppRoot() {
  const [status, setStatus] = useState<DesktopState>({ phase: "loading" });
  const [service] = useState(createDesktopBackend);
  const [refreshing, setRefreshing] = useState(false);
  const mounted = useRef(false);
  const refresh = useCallback(async () => {
    try {
      const next = await service.refresh();
      if (mounted.current) setStatus(previous => previous.phase === "ready"
        ? { ...previous, info: { ...previous.info, appleService: next.appleService }, connection: next.connection }
        : previous);
    } catch {
      if (mounted.current) setStatus(previous => previous.phase === "ready"
        ? { ...previous, connection: "unavailable" } : previous);
    }
  }, [service]);

  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    mounted.current = true;
    void readDesktopStatus().then(async info => {
      if (!active) return;
      setStatus({ phase: "ready", info, connection: "checking" });
      if (info.smokeTest) {
        await service.refresh();
        const details = await readDeviceDetails("smoke");
        if (details.properties.length || details.components.length ||
            details.battery?.source !== "Simulated" || details.battery.status !== "reported" ||
            details.battery.cycleCount !== 0 || details.battery.capacityRatioPercent !== 92) {
          throw new Error("Unexpected smoke device details");
        }
        const photos = await listPreviewPhotos();
        if (photos.length !== 3 || photos[0].name !== photos[1].name) throw new Error("Invalid photo fixture");
        const exported = await exportPreviewPhotos([photos[0].id, photos[1].id]);
        if (exported.files.join(",") !== "IMG_001.png,IMG_001-2.png") throw new Error("Invalid photo export");
        const deviceMedia = await listDevicePhotos("smoke").then(() => null, error => error);
        if (deviceMedia !== "operation_unavailable") throw new Error("Device media is accessible in smoke mode");
        const footer = document.querySelector<HTMLElement>(".shell-foot");
        const workspace = document.querySelector<HTMLElement>(".shell-main");
        if (!footer || !workspace || getComputedStyle(footer).gridRowStart !== "foot" ||
            getComputedStyle(workspace).gridRowStart !== "main") {
          throw new Error("Invalid desktop grid");
        }
        const bounds = footer.parentElement!.getBoundingClientRect();
        const bottom = footer.getBoundingClientRect();
        if (bounds.height > 0 && (Math.abs(bottom.bottom - bounds.bottom) > 1 ||
            workspace.getBoundingClientRect().bottom > bottom.top + 1)) {
          throw new Error("Invalid desktop footer position");
        }
        if (active) await finishDesktopSmoke();
        return;
      }
      const poll = () => {
        if (!active) return;
        void refresh().finally(() => { if (active) timer = window.setTimeout(poll, 2500); });
      };
      poll();
    }).catch(() => { if (active) setStatus({ phase: "unavailable" }); });
    return () => {
      active = false;
      mounted.current = false;
      window.clearTimeout(timer);
    };
  }, [service, refresh]);

  const manualRefresh = useCallback(() => {
    setRefreshing(true);
    void refresh().finally(() => { if (mounted.current) setRefreshing(false); });
  }, [refresh]);

  return <App backend={service.backend} desktop={status}
    onRefreshDevices={status.phase === "ready" ? manualRefresh : undefined} refreshingDevices={refreshing} />;
}

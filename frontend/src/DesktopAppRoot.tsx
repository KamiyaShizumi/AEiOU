// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from "react";
import { App } from "./App.tsx";
import { desktopBackend, finishDesktopSmoke, readDesktopStatus, type DesktopState } from "./backend/desktop.ts";

export function DesktopAppRoot() {
  const [status, setStatus] = useState<DesktopState>({ phase: "loading" });

  useEffect(() => {
    let active = true;
    readDesktopStatus().then(
      info => { if (active) setStatus({ phase: "ready", info }); },
      () => { if (active) setStatus({ phase: "unavailable" }); },
    );
    return () => { active = false; };
  }, []);

  useEffect(() => {
    if (status.phase === "ready" && status.info.smokeTest) {
      void finishDesktopSmoke().catch(() => setStatus({ phase: "unavailable" }));
    }
  }, [status]);

  return <App backend={desktopBackend} desktop={status} />;
}

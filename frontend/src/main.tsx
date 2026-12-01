// SPDX-License-Identifier: GPL-3.0-or-later

import { StrictMode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { createMockBackend, type MockScenario } from "../../shared/frontend/mock.ts";
import { App } from "./App.tsx";
import type { SimulationController } from "./backend/context.tsx";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/components.css";
import "./styles/app.css";

function DevAppRoot() {
  const [scenario, setScenario] = useState<MockScenario>("ready");
  const [autoStep, setAutoStep] = useState(true);

  const session = useMemo(
    () =>
      createMockBackend({
        scenario,
        stepIntervalMs: autoStep ? 450 : null,
      }),
    [scenario, autoStep],
  );

  const sessionRef = useRef(session);
  sessionRef.current = session;

  useEffect(() => {
    return () => {
      session.dispose();
    };
  }, [session]);

  const advance = useCallback(() => {
    sessionRef.current.advance();
  }, []);

  const setDeviceConnected = useCallback((deviceId: string, connected: boolean) => {
    sessionRef.current.setDeviceConnected(deviceId, connected);
  }, []);

  const simulation: SimulationController = useMemo(
    () => ({
      scenario,
      setScenario,
      autoStep,
      setAutoStep,
      advance,
      setDeviceConnected,
    }),
    [scenario, autoStep, advance, setDeviceConnected],
  );

  return <App backend={session.backend} simulation={simulation} />;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <DevAppRoot />
  </StrictMode>,
);

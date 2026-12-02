// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from "react";
import { createMockBackend, type MockScenario } from "../../shared/frontend/mock.ts";
import { App } from "./App.tsx";

export function DevAppRoot() {
  const [scenario, setScenario] = useState<MockScenario>("ready");
  const [autoStep, setAutoStep] = useState(true);
  const [session, setSession] = useState<ReturnType<typeof createMockBackend> | null>(null);

  useEffect(() => {
    const next = createMockBackend({ scenario, stepIntervalMs: null });
    setSession(next);
    return () => next.dispose();
  }, [scenario]);

  useEffect(() => {
    session?.setStepInterval(autoStep ? 450 : null);
  }, [session, autoStep]);

  if (!session) return null;
  return (
    <App
      backend={session.backend}
      simulation={{
        scenario,
        setScenario,
        autoStep,
        setAutoStep,
        advance: session.advance,
        setDeviceConnected: session.setDeviceConnected,
      }}
    />
  );
}

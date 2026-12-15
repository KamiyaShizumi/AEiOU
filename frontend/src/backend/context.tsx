// SPDX-License-Identifier: GPL-3.0-or-later

import {
  createContext,
  useContext,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import type {
  AeiouBackend,
  BackendResult,
  BackendSnapshot,
  BackupMode,
  BackupTask,
  DeviceDetails,
} from "../../../shared/frontend/contract.ts";
import type { MockScenario } from "../../../shared/frontend/mock.ts";

export interface SimulationController {
  readonly scenario: MockScenario;
  readonly setScenario: (scenario: MockScenario) => void;
  readonly autoStep: boolean;
  readonly setAutoStep: (auto: boolean) => void;
  readonly advance: () => void;
  readonly setDeviceConnected: (deviceId: string, connected: boolean) => void;
}

interface BackendContextValue {
  readonly backend: AeiouBackend;
  readonly simulation?: SimulationController;
}

const BackendContext = createContext<BackendContextValue | null>(null);

export function BackendProvider({
  backend,
  simulation,
  children,
}: {
  readonly backend: AeiouBackend;
  readonly simulation?: SimulationController;
  readonly children: ReactNode;
}) {
  return (
    <BackendContext.Provider value={{ backend, simulation }}>
      {children}
    </BackendContext.Provider>
  );
}

export function useBackendSnapshot(): BackendSnapshot {
  const ctx = useContext(BackendContext);
  if (!ctx) throw new Error("useBackendSnapshot must be used within BackendProvider");
  return useSyncExternalStore(ctx.backend.subscribe, ctx.backend.getSnapshot);
}

export function useBackendActions(): {
  startBackup: (request: { deviceId: string; mode: BackupMode }) => Promise<BackendResult<BackupTask>>;
  cancelBackup: (taskId: string) => Promise<BackendResult<BackupTask>>;
  readDeviceDetails: (deviceId: string) => Promise<BackendResult<DeviceDetails>>;
} {
  const ctx = useContext(BackendContext);
  if (!ctx) throw new Error("useBackendActions must be used within BackendProvider");
  return {
    startBackup: ctx.backend.startBackup,
    cancelBackup: ctx.backend.cancelBackup,
    readDeviceDetails: ctx.backend.readDeviceDetails,
  };
}

export function useSimulationController(): SimulationController | undefined {
  const ctx = useContext(BackendContext);
  if (!ctx) throw new Error("useSimulationController must be used within BackendProvider");
  return ctx.simulation;
}

// SPDX-License-Identifier: GPL-3.0-or-later

import { useCallback, useEffect, useState } from "react";
import type { DeviceDetails, DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { useBackendActions } from "../backend/context.tsx";

export type DeviceDetailsState =
  | { readonly phase: "idle" }
  | { readonly phase: "loading" }
  | { readonly phase: "ready"; readonly details: DeviceDetails }
  | { readonly phase: "unavailable" };

export function useDeviceDetails(device: DeviceSnapshot | undefined): DeviceDetailsState & {
  readonly retry: () => void;
} {
  const { readDeviceDetails } = useBackendActions();
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<{
    readonly deviceId: string;
    readonly attempt: number;
    readonly result: Exclude<DeviceDetailsState, { phase: "idle" }>;
  }>();
  const deviceId = device?.connection === "connected" && device.trust === "trusted"
    ? device.id
    : undefined;

  useEffect(() => {
    if (!deviceId) {
      setState(undefined);
      return;
    }
    let active = true;
    setState({ deviceId, attempt, result: { phase: "loading" } });
    void readDeviceDetails(deviceId).then(
      (result) => {
        if (!active) return;
        setState({
          deviceId,
          attempt,
          result: result.ok ? { phase: "ready", details: result.value } : { phase: "unavailable" },
        });
      },
      () => {
        if (active) setState({ deviceId, attempt, result: { phase: "unavailable" } });
      },
    );
    return () => {
      active = false;
    };
  }, [deviceId, attempt, readDeviceDetails]);

  const retry = useCallback(() => {
    setAttempt((n) => n + 1);
  }, []);

  if (!deviceId) return { phase: "idle", retry };
  if (state?.deviceId !== deviceId || state.attempt !== attempt) return { phase: "loading", retry };
  return { ...state.result, retry };
}

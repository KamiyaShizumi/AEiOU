// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from "@tauri-apps/api/core";
import { contractVersion, type AeiouBackend, type BackendSnapshot } from "../../../shared/frontend/contract.ts";

const appleServiceStates = ["running", "stopped", "missing", "transitioning", "unavailable"] as const;
export type AppleServiceState = (typeof appleServiceStates)[number];

export interface DesktopInfo {
  readonly dataDir: string;
  readonly appleService: AppleServiceState;
  readonly webviewVersion: string | null;
  readonly smokeTest: boolean;
}

export type DesktopState =
  | { readonly phase: "loading" | "unavailable" }
  | { readonly phase: "ready"; readonly info: DesktopInfo };

const snapshot: BackendSnapshot = {
  source: "native",
  contractVersion,
  devices: [],
  backups: [],
};

export const desktopBackend: AeiouBackend = {
  getSnapshot: () => snapshot,
  subscribe: () => () => {},
  startBackup: async () => ({ ok: false, error: "operation_unavailable" }),
  cancelBackup: async () => ({ ok: false, error: "operation_unavailable" }),
};

export async function readDesktopStatus(): Promise<DesktopInfo> {
  const response = await invoke<DesktopInfo>("desktop_status");
  if (
    typeof response?.dataDir !== "string" || !response.dataDir ||
    !appleServiceStates.includes(response.appleService) ||
    (response.webviewVersion !== null && typeof response.webviewVersion !== "string") ||
    typeof response.smokeTest !== "boolean"
  ) {
    throw new Error("Invalid AEiOU desktop status");
  }
  return response;
}

export function finishDesktopSmoke(): Promise<void> {
  return invoke("finish_desktop_smoke");
}

export function openDeveloperProfile(): Promise<void> {
  return invoke("open_developer_profile");
}

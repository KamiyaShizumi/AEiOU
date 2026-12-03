// SPDX-License-Identifier: GPL-3.0-or-later

import { StrictMode } from "react";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { DesktopAppRoot } from "../DesktopAppRoot.tsx";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

afterEach(() => {
  ipc.mockReset();
  window.localStorage.removeItem("aeiou.locale");
});

it("shows native host status and portable data without mock device or storage values", async () => {
  const info = {
    appleService: "running",
    dataDir: "D:\\AEiOU\\data",
    backupDir: "D:\\AEiOU\\data\\backups",
    webviewVersion: "151.0.4129.72",
    smokeTest: false,
  };
  const task = { id: "task", deviceId: "USB 1", mode: "full", state: "preparing", canCancel: true,
    bytesTransferred: 0, totalBytes: null, bytesPerSecond: null, error: null };
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return info;
    if (command === "begin_backup") return task;
    return {
      connection: "ready", appleService: "running", backups: [],
      devices: [{ id: "USB 1", connection: "connected", trust: "trusted", model: "iPhone16,2",
        osVersion: "18.5", backupModes: ["full"],
        measurements: [{ kind: "battery_level_percent", status: "available", value: 0 }] }],
    };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<StrictMode><DesktopAppRoot /></StrictMode>);

  expect(await screen.findByRole("heading", { name: "iPhone16,2" })).toBeInTheDocument();
  expect(ipc).toHaveBeenCalledWith("desktop_status");
  expect(screen.queryByText("Simulated iPad")).not.toBeInTheDocument();
  expect(within(screen.getByRole("contentinfo")).getByText("Connected devices: 1")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Start Full Backup" }));
  expect(ipc).toHaveBeenCalledWith("begin_backup", { mode: "full", deviceId: "USB 1" });
  expect(screen.getByText("D:\\AEiOU\\data\\backups")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Settings & Storage" }));
  expect(screen.getByText("D:\\AEiOU\\data")).toBeInTheDocument();
  expect(screen.queryByText(/12\.4 MB/)).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "About AEiOU" }));
  expect(screen.getByText("151.0.4129.72")).toBeInTheDocument();
});

it("uses the system theme first and follows changes until a manual choice", async () => {
  const previous = Object.getOwnPropertyDescriptor(window, "matchMedia");
  let current = true;
  let change: () => void = () => {};
  Object.defineProperty(window, "matchMedia", { configurable: true, value: vi.fn(() => ({
    get matches() { return current; },
    addEventListener: (_: string, handler: () => void) => { change = handler; },
    removeEventListener: vi.fn(),
  })) });
  ipc.mockRejectedValue(new Error("IPC unavailable"));
  window.localStorage.setItem("aeiou.locale", "en");
  try {
    render(<DesktopAppRoot />);
    expect(document.documentElement.dataset.theme).toBe("dark");
    act(() => { current = false; change(); });
    expect(document.documentElement.dataset.theme).toBe("light");
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Settings & Storage" }));
    await user.click(screen.getByRole("radio", { name: "Light" }));
    act(() => { current = true; change(); });
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(window.localStorage.getItem("aeiou.theme")).toBe("light");
  } finally {
    if (previous) Object.defineProperty(window, "matchMedia", previous);
    else Reflect.deleteProperty(window, "matchMedia");
  }
});

it("keeps the native entry on failure without switching to simulated devices", async () => {
  ipc.mockRejectedValue(new Error("IPC unavailable"));
  window.localStorage.setItem("aeiou.locale", "en");
  render(<DesktopAppRoot />);
  expect(await screen.findByRole("heading", { name: "The desktop service is unavailable" })).toBeInTheDocument();
  expect(screen.queryByText("Simulated iPad")).not.toBeInTheDocument();
});

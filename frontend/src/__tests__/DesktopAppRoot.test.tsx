// SPDX-License-Identifier: GPL-3.0-or-later

import { Profiler, StrictMode } from "react";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { DesktopAppRoot } from "../DesktopAppRoot.tsx";
import { buildSanitizedDiagnosticsPayload } from "../backend/format.ts";
import type { BackendSnapshot, DeviceDetails, DeviceSnapshot } from "../../../shared/frontend/contract.ts";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({
  invoke: ipc,
  Channel: class<T> {
    constructor(readonly onmessage: (value: T) => void) {}
  },
}));

const originalMatchMedia = window.matchMedia;

afterEach(() => {
  ipc.mockReset();
  vi.restoreAllMocks();
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    writable: true,
    value: originalMatchMedia,
  });
  window.localStorage.removeItem("aeiou.locale");
  window.localStorage.removeItem("aeiou.theme");
});

const baseInfo = {
  appleService: "running",
  dataDir: "D:\\AEiOU\\data",
  backupDir: "D:\\AEiOU\\data\\backups",
  webviewVersion: "151.0.4129.72",
  smokeTest: false,
};

it("copies on-screen battery numbers without synthetic device or battery serials", () => {
  const device: DeviceSnapshot = {
    id: "fixture-private-device-id", serialNumber: "SYNTHETIC-DEVICE-SERIAL",
    connection: "connected", trust: "trusted", model: null, osVersion: null, backupModes: [],
    measurements: [{ kind: "battery_level_percent", status: "available", value: 0, source: "Simulated" }],
  };
  const details: DeviceDetails = {
    properties: [], components: [{ key: "battery_serial", value: "SYNTHETIC-BATTERY-SERIAL", source: "Simulated" }],
    battery: {
      status: "reported", source: "Simulated", sampledAtUnixMs: null, cycleCount: 0,
      voltageMv: null, fullChargeCapacityMah: 3680, designCapacityMah: 4000, capacityRatioPercent: 92,
    },
  };
  const snapshot = { contractVersion: "0.5.0", source: "simulated" } as BackendSnapshot;
  const report = buildSanitizedDiagnosticsPayload(snapshot, device, details);
  expect(report).not.toMatch(/SYNTHETIC-.*SERIAL|fixture-private-device-id/);
  expect(JSON.parse(report).device.battery).toMatchObject({ cycleCount: 0, capacityRatioPercent: 92 });
  expect(JSON.parse(buildSanitizedDiagnosticsPayload(snapshot, { ...device, connection: "disconnected" }, details))
    .device.battery).toBeNull();
});

it("shows native host status without simulated devices and reports connected count", async () => {
  const task = {
    id: "task-1",
    deviceId: "USB 1",
    mode: "full",
    state: "preparing",
    canCancel: true,
    bytesTransferred: 0,
    totalBytes: null,
    bytesPerSecond: null,
    error: null,
  };
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "begin_backup") return task;
    return {
      connection: "ready",
      appleService: "running",
      backups: [],
      devices: [
        {
          id: "USB 1",
          connection: "connected",
          trust: "trusted",
          model: "iPhone16,2",
          osVersion: "18.5",
          backupModes: ["full"],
          measurements: [{ kind: "battery_level_percent", status: "available", value: 0 }],
        },
      ],
    };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<StrictMode><DesktopAppRoot /></StrictMode>);

  expect(await screen.findByRole("heading", { name: "iPhone16,2" })).toBeInTheDocument();
  expect(screen.queryByText("Simulated iPad")).not.toBeInTheDocument();
  expect(screen.queryByText("Simulated data")).not.toBeInTheDocument();
  expect(within(screen.getByRole("contentinfo")).getByText("Connected devices: 1")).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Backups" }));
  await user.click(screen.getByRole("button", { name: "Start full backup" }));
  expect(ipc).toHaveBeenCalledWith("begin_backup", { deviceId: "USB 1", mode: "full" });
});

it("follows system theme until user explicitly picks a theme", async () => {
  let listener: ((event: MediaQueryListEvent) => void) | undefined;
  let darkMatches = true;
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    writable: true,
    value: vi.fn().mockImplementation(() => ({
      get matches() { return darkMatches; },
      addEventListener: (_: string, fn: (e: MediaQueryListEvent) => void) => { listener = fn; },
      removeEventListener: vi.fn(),
    })),
  });
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return baseInfo;
    return { connection: "ready", appleService: "running", backups: [], devices: [] };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);

  expect(document.documentElement.dataset.theme).toBe("dark");
  darkMatches = false;
  act(() => { listener?.({ matches: false } as MediaQueryListEvent); });
  expect(document.documentElement.dataset.theme).toBe("light");

  await user.click(screen.getByRole("button", { name: "Settings" }));
  await user.click(screen.getByRole("radio", { name: "Dark" }));
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(window.localStorage.getItem("aeiou.theme")).toBe("dark");
});

it("keeps native entry on desktop_status failure without falling back to simulated data", async () => {
  ipc.mockRejectedValue(new Error("host down"));
  window.localStorage.setItem("aeiou.locale", "en");
  render(<DesktopAppRoot />);

  expect(await within(screen.getByRole("contentinfo")).findByText("Native desktop backend unavailable")).toBeInTheDocument();
  expect(screen.queryByText("Simulated iPad")).not.toBeInTheDocument();
});

it("opens the synthetic photo route, keeps selections across folder filters and handles export cancellation", async () => {
  let finishExport: (result: { directory: string; files: string[] }) => void = () => {};
  let failExport: (error: string) => void = () => {};
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return { ...baseInfo, photoPreview: true };
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "unavailable", backups: [], devices: [] };
    if (command === "photo_preview_list") {
      return [
        { id: 1, album: "camera", name: "IMG_001.png", bytes: 68 },
        { id: 2, album: "shared", name: "IMG_001.png", bytes: 68 },
      ];
    }
    if (command === "photo_preview_export") {
      return new Promise((resolve, reject) => {
        finishExport = resolve;
        failExport = reject;
      });
    }
    if (command === "photo_preview_cancel") failExport("cancelled");
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);

  expect(await screen.findByRole("heading", { name: "Photo export" })).toBeInTheDocument();
  await user.click(await screen.findByRole("checkbox", { name: "Select IMG_001.png from Camera" }));
  await user.click(screen.getByRole("radio", { name: "Shared" }));
  expect(screen.queryByRole("checkbox", { name: "Select IMG_001.png from Camera" })).not.toBeInTheDocument();
  await user.click(screen.getByRole("checkbox", { name: "Select IMG_001.png from Shared" }));
  expect(screen.getByText("Selected: 2")).toBeInTheDocument();

  const start = screen.getByRole("button", { name: "Export selected files" });
  await user.click(start);
  expect(ipc).toHaveBeenCalledWith("photo_preview_export", { ids: [1, 2] });
  await user.click(screen.getByRole("button", { name: "Cancel export" }));
  expect(await screen.findByText("Export cancelled.")).toBeInTheDocument();
  expect(start).toBeEnabled();

  await user.click(start);
  act(() => { finishExport({ directory: "Synthetic output", files: ["IMG_001.png", "IMG_001-2.png"] }); });
  expect(await screen.findByText("Exported and verified 2 files.")).toBeInTheDocument();
  expect(screen.getByText("Synthetic output")).toBeInTheDocument();
});

it("reads only the selected trusted device and discards a late index when the selection changes", async () => {
  const devices = ["Trusted phone A", "Trusted phone B", "Untrusted phone"].map((model, index) => ({
    id: `USB ${index + 1}`,
    connection: "connected",
    trust: index === 2 ? "trust_required" : "trusted",
    model,
    measurements: [],
    backupModes: [],
  }));
  let completeFirst: (index: object) => void = () => {};
  let nextReadFails = false;
  ipc.mockImplementation(async (command: string, args?: { deviceId: string }) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "running", backups: [], devices };
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "list_device_photos") {
      if (args?.deviceId === "USB 1") return new Promise<object>(resolve => { completeFirst = resolve; });
      if (nextReadFails) throw "backend_unavailable";
      return { entries: [], limited: false };
    }
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);
  await screen.findByRole("button", { name: "Trusted phone A" });
  await user.click(screen.getByRole("button", { name: "Photos and videos" }));
  const read = () => user.click(screen.getByRole("button", { name: "Read media list" }));
  await read();
  expect(ipc).toHaveBeenCalledWith("list_device_photos", { deviceId: "USB 1" });

  await user.click(screen.getByRole("button", { name: "Trusted phone B" }));
  act(() => {
    completeFirst({ entries: [{ folder: "Camera", name: "SYNTHETIC.JPG", bytes: 100 }], limited: false });
  });
  expect(screen.queryByText("SYNTHETIC.JPG")).not.toBeInTheDocument();
  await read();
  expect(ipc).toHaveBeenCalledWith("list_device_photos", { deviceId: "USB 2" });
  expect(await screen.findByText("No supported files were found in the camera folder.")).toBeInTheDocument();
  nextReadFails = true;
  await read();
  expect(await screen.findByText("Could not read the media list. Check the connection and try again."))
    .toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Untrusted phone" }));
  expect(screen.queryByRole("button", { name: "Read media list" })).not.toBeInTheDocument();
  expect(ipc).not.toHaveBeenCalledWith("list_device_photos", { deviceId: "USB 3" });
});

it("does not carry a late Live Photo result to another device", async () => {
  const devices = ["Pair phone A", "Pair phone B"].map((model, index) => ({
    id: `USB ${index + 1}`, model, connection: "connected", trust: "trusted", measurements: [], backupModes: [],
  }));
  let finishCheck: (result: object) => void = () => {};
  ipc.mockImplementation(async (command: string, args?: { deviceId: string }) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "running", backups: [], devices };
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "list_device_photos") return {
      scanId: args?.deviceId === "USB 1" ? "scan-a" : "scan-b",
      entries: ["STILL.JPG", "MOTION.MOV"].map(name => ({ folder: "Synthetic", name, bytes: 12 })),
      limited: false,
    };
    if (command === "check_live_photos") return new Promise<object>(resolve => { finishCheck = resolve; });
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);
  await screen.findByRole("button", { name: "Pair phone A" });
  await user.click(screen.getByRole("button", { name: "Photos and videos" }));
  const read = () => user.click(screen.getByRole("button", { name: "Read media list" }));
  await read();
  for (const box of await screen.findAllByRole("checkbox")) await user.click(box);
  await user.click(screen.getByRole("button", { name: "Check Live Photos" }));
  expect(ipc).toHaveBeenCalledWith("check_live_photos", { deviceId: "USB 1", scanId: "scan-a", entries: [0, 1] });
  await user.click(screen.getByRole("button", { name: "Pair phone B" }));
  await read();
  await screen.findAllByRole("checkbox");
  await act(async () => finishCheck({ entries: [[0, "matched"], [1, "matched"]], pairs: [{ photo: 0, video: 1 }] }));
  expect(screen.queryByRole("button", { name: "Select this pair" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Check Live Photos" })).toBeDisabled();
  expect(ipc).not.toHaveBeenCalledWith("export_device_photos", expect.anything());
});

it("requests a thumbnail only after activation and releases it when the current list changes", async () => {
  const devices = ["Preview phone A", "Preview phone B"].map((model, index) => ({
    id: `USB ${index + 1}`, model, connection: "connected", trust: "trusted", measurements: [], backupModes: [],
  }));
  const create = vi.fn().mockReturnValueOnce("blob:synthetic-a").mockReturnValueOnce("blob:synthetic-b");
  const revoke = vi.fn();
  vi.stubGlobal("URL", Object.assign(class extends URL {}, { createObjectURL: create, revokeObjectURL: revoke }));
  let complete: (bytes: ArrayBuffer) => void = () => {};
  let scans = 0;
  ipc.mockImplementation(async (command: string, args) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "running", backups: [], devices };
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "list_device_photos") return {
      scanId: `preview-${++scans}`, limited: false,
      entries: [
        { folder: "Camera", name: "PORTRAIT.JPG", bytes: 2048 },
        { folder: "Camera", name: "LANDSCAPE.PNG", bytes: 4096 },
        { folder: "Camera", name: "PHOTO.HEIC", bytes: 256 },
        { folder: "Camera", name: "RAW.DNG", bytes: 256 },
      ],
    };
    if (command === "read_photo_thumbnail") {
      if (args.entryId === 0) return new ArrayBuffer(10);
      return new Promise(resolve => { complete = resolve; });
    }
  });
  try {
    window.localStorage.setItem("aeiou.locale", "en");
    const user = userEvent.setup();
    render(<DesktopAppRoot />);
    await screen.findByRole("button", { name: "Preview phone A" });
    await user.click(screen.getByRole("button", { name: "Photos and videos" }));
    const read = () => user.click(screen.getByRole("button", { name: "Read media list" }));
    await read();
    const portrait = () => screen.findByRole("button", { name: "Load thumbnail: PORTRAIT.JPG from Camera" });
    const landscape = () => screen.getByRole("button", { name: "Load thumbnail: LANDSCAPE.PNG from Camera" });
    expect(await portrait()).toBeEnabled();
    expect(screen.getByText("No thumbnail")).toBeInTheDocument();
    expect(ipc.mock.calls.some(([command]) => command === "read_photo_thumbnail")).toBe(false);
    await user.click(await portrait());
    expect(await screen.findByRole("img", { name: "PORTRAIT.JPG from Camera" })).toBeInTheDocument();
    expect(ipc).toHaveBeenCalledWith("read_photo_thumbnail", {
      deviceId: "USB 1", scanId: "preview-1", entryId: 0, requestId: expect.any(String),
    });
    await user.click(screen.getByRole("button", { name: "Load thumbnail: PHOTO.HEIC from Camera" }));
    const heic = ipc.mock.calls.find(([command, args]) => command === "read_photo_thumbnail" && args.entryId === 2);
    await user.click(screen.getByRole("button", { name: "Cancel thumbnail" }));
    expect(ipc).toHaveBeenCalledWith("cancel_photo_thumbnail", { requestId: heic?.[1].requestId });
    await act(async () => { complete(new ArrayBuffer(10)); });
    expect(screen.queryByRole("img", { name: "PHOTO.HEIC from Camera" })).not.toBeInTheDocument();
    await user.click(await landscape());
    await read();
    expect(revoke).toHaveBeenCalledWith("blob:synthetic-a");
    await act(async () => { complete(new ArrayBuffer(10)); });
    expect(create).toHaveBeenCalledTimes(1);
    await user.click(await portrait());
    expect(await screen.findByRole("img", { name: "PORTRAIT.JPG from Camera" })).toBeInTheDocument();
    await user.click(await landscape());
    await user.click(screen.getByRole("button", { name: "Preview phone B" }));
    await act(async () => { complete(new ArrayBuffer(10)); });
    expect(revoke).toHaveBeenCalledWith("blob:synthetic-b");
    expect(create).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("img", { name: "PORTRAIT.JPG from Camera" })).not.toBeInTheDocument();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("keeps broken images and unsupported HEIC decoding selectable for original export", async () => {
  ipc.mockImplementation(async (command: string, args) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "running", backups: [], devices: [
      { id: "USB 1", model: "Test photo phone", connection: "connected", trust: "trusted", measurements: [], backupModes: [] },
    ] };
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "list_device_photos") return {
      scanId: "synthetic-index", limited: false, entries: [
        { folder: "Camera", name: "BROKEN.JPG", bytes: 256 },
        { folder: "Camera", name: "NO-CODEC.HEIC", bytes: 256 },
      ],
    };
    if (command === "choose_photo_destination") return { id: "synthetic-folder", displayPath: "Synthetic" };
    if (command === "read_photo_thumbnail") throw args.entryId === 0 ? "invalid_image" : "decoder_unavailable";
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);
  await screen.findByRole("button", { name: "Test photo phone" });
  await user.click(screen.getByRole("button", { name: "Photos and videos" }));
  await user.click(screen.getByRole("button", { name: "Read media list" }));
  await user.click(await screen.findByRole("button", { name: "Load thumbnail: BROKEN.JPG from Camera" }));
  expect(await screen.findByText("Could not decode")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Load thumbnail: NO-CODEC.HEIC from Camera" }));
  expect(await screen.findByText("A HEIC decoder is unavailable on this Windows system")).toBeInTheDocument();
  const selection = screen.getByRole("checkbox", { name: "Select BROKEN.JPG from Camera" });
  await user.click(selection);
  await user.click(screen.getByRole("button", { name: "Choose Folder…" }));
  expect(selection).toBeChecked();
  expect(screen.getByRole("button", { name: "Export selected originals" })).toBeEnabled();
});

it("exports only checked originals and cancels the pinned task when changing devices", async () => {
  const devices = ["Trusted phone A", "Trusted phone B"].map((model, index) => ({
    id: `USB ${index + 1}`, model, connection: "connected", trust: "trusted", measurements: [], backupModes: [],
  }));
  let resolveExport: (value: unknown) => void = () => {};
  ipc.mockImplementation(async (command: string, args) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "running", backups: [], devices };
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "list_device_photos") return {
      scanId: "synthetic-scan-a", limited: false,
      entries: [
        { folder: "Camera", name: "FIRST.MOV", bytes: 256 },
        { folder: "Camera", name: "SECOND.MOV", bytes: 512 },
      ],
    };
    if (command === "choose_photo_destination") return { id: "synthetic-folder", displayPath: "D:\\Synthetic" };
    if (command === "export_device_photos") {
      args.progress.onmessage({ phase: "transferring", bytesDone: 128, totalBytes: 256, filesDone: 0, totalFiles: 1 });
      return new Promise(resolve => { resolveExport = resolve; });
    }
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);
  await screen.findByRole("button", { name: "Trusted phone A" });
  await user.click(screen.getByRole("button", { name: "Photos and videos" }));
  await user.click(screen.getByRole("button", { name: "Read media list" }));
  await user.click(await screen.findByRole("checkbox", { name: "Select FIRST.MOV from Camera" }));
  const start = screen.getByRole("button", { name: "Export selected originals" });
  expect(start).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Choose Folder…" }));
  expect(await screen.findByText("D:\\Synthetic")).toBeInTheDocument();
  await user.click(start);
  expect(await screen.findByRole("progressbar")).toHaveAttribute("value", "128");
  const call = ipc.mock.calls.find(([command]) => command === "export_device_photos");
  expect(call?.[1].request).toEqual({
    id: expect.any(String), deviceId: "USB 1", scanId: "synthetic-scan-a", selected: [0], destinationId: "synthetic-folder",
  });
  await user.click(screen.getByRole("button", { name: "Trusted phone B" }));
  expect(ipc).toHaveBeenCalledWith("cancel_device_photo_export", { id: call?.[1].request.id });
  act(() => { resolveExport({ folder: "Synthetic", files: [{ name: "FIRST.MOV" }] }); });
  expect(screen.queryByText("Exported and verified 1 originals")).not.toBeInTheDocument();
  expect(screen.queryByText("FIRST.MOV")).not.toBeInTheDocument();
});

it("keeps the folder and selection on dialog cancellation and ignores a late choice after switching devices", async () => {
  const devices = ["Trusted phone A", "Trusted phone B"].map((model, index) => ({
    id: `USB ${index + 1}`, model, connection: "connected", trust: "trusted", measurements: [], backupModes: [],
  }));
  let complete: (choice: unknown) => void = () => {};
  let picks = 0;
  ipc.mockImplementation(async (command: string, args) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "desktop_snapshot") return { connection: "ready", appleService: "running", backups: [], devices };
    if (command === "read_device_details") return { properties: [], components: [] };
    if (command === "list_device_photos") return {
      scanId: `scan-${args.deviceId}`, limited: false,
      entries: [{ folder: "Camera", name: "FIRST.MOV", bytes: 256 }],
    };
    if (command === "choose_photo_destination") {
      picks += 1;
      if (picks === 1) return { id: "first-folder", displayPath: "Synthetic first folder" };
      if (picks === 2) return null;
      return new Promise(resolve => { complete = resolve; });
    }
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);
  await screen.findByRole("button", { name: "Trusted phone A" });
  await user.click(screen.getByRole("button", { name: "Photos and videos" }));
  const read = () => user.click(screen.getByRole("button", { name: "Read media list" }));
  await read();
  const item = await screen.findByRole("checkbox", { name: "Select FIRST.MOV from Camera" });
  await user.click(item);
  await user.click(screen.getByRole("button", { name: "Choose Folder…" }));
  expect(await screen.findByText("Synthetic first folder")).toBeInTheDocument();
  expect(ipc).toHaveBeenCalledWith("choose_photo_destination", {
    deviceId: "USB 1", scanId: "scan-USB 1", simplifiedChinese: false,
  });
  const change = screen.getByRole("button", { name: "Change Folder…" });
  await user.click(change);
  expect(item).toBeChecked();
  expect(screen.getByText("Synthetic first folder")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Export selected originals" })).toBeEnabled();
  expect(ipc.mock.calls.some(([command]) => command === "export_device_photos")).toBe(false);

  await user.click(change);
  expect(change).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "Trusted phone B" }));
  await read();
  expect(await screen.findByText("No folder selected")).toBeInTheDocument();
  await act(async () => { complete({ id: "late-folder", displayPath: "Late synthetic choice" }); });
  expect(screen.queryByText("Late synthetic choice")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Export selected originals" })).toBeDisabled();
});

it("shows serials locally and omits them from copied sanitized diagnostics JSON", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "read_device_details") {
      return {
        properties: [{ key: "serial_number", value: "SN-SECRET-01", source: "Lockdown" }],
        components: [{ key: "battery_serial", value: "BAT-SECRET-02", source: "IORegistry" }],
      };
    }
    return {
      connection: "ready",
      appleService: "running",
      backups: [],
      devices: [
        {
          id: "USB 1",
          connection: "connected",
          trust: "trusted",
          model: "iPhone15,2",
          osVersion: "18.7",
          serialNumber: "SN-SECRET-01",
          backupModes: ["full"],
          measurements: [],
        },
      ],
    };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });
  render(<DesktopAppRoot />);

  expect(await screen.findByText("SN-SECRET-01")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Power & Diagnostics" }));
  expect(await screen.findByText("BAT-SECRET-02")).toBeInTheDocument();

  await user.click(screen.getByRole("button", { name: "Copy diagnostics JSON (serials omitted)" }));
  expect(writeText).toHaveBeenCalledTimes(1);
  const exported = writeText.mock.calls[0][0] as string;
  expect(exported).not.toContain("SN-SECRET-01");
  expect(exported).not.toContain("BAT-SECRET-02");
});

it("hides serials after a discovery failure until the device is connected and trusted again", async () => {
  const firstSerial = "SYNTHETIC-SERIAL-01";
  const nextSerial = "SYNTHETIC-SERIAL-02";
  let discoveryFails = false;
  let trust = "trusted";
  let serialNumber = firstSerial;
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "read_device_details") return { properties: [], components: [] };
    if (discoveryFails) throw new Error("Synthetic discovery failure");
    return {
      connection: "ready",
      appleService: "running",
      backups: [],
      devices: [{
        id: "USB 1",
        connection: "connected",
        trust,
        model: "Test phone",
        serialNumber,
        backupModes: [],
        measurements: [],
      }],
    };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<DesktopAppRoot />);
  const main = within(screen.getByRole("main"));
  const footer = within(screen.getByRole("contentinfo"));
  const refresh = () => user.click(screen.getByRole("button", { name: "Refresh devices" }));

  expect(await main.findByText(firstSerial)).toBeInTheDocument();
  expect(main.getByRole("button", { name: "Copy serial" })).toBeInTheDocument();

  discoveryFails = true;
  await refresh();
  expect(await footer.findByText("Connected devices: 0")).toBeInTheDocument();
  expect(main.getByText("Disconnected")).toBeInTheDocument();
  expect(main.queryByText(firstSerial)).not.toBeInTheDocument();
  expect(main.queryByRole("button", { name: "Copy serial" })).not.toBeInTheDocument();

  discoveryFails = false;
  trust = "trust_required";
  await refresh();
  expect(await main.findByText("Trust required")).toBeInTheDocument();
  expect(main.queryByText(firstSerial)).not.toBeInTheDocument();
  expect(main.queryByRole("button", { name: "Copy serial" })).not.toBeInTheDocument();

  trust = "trusted";
  serialNumber = nextSerial;
  await refresh();
  expect(await main.findByText(nextSerial)).toBeInTheDocument();
  expect(main.queryByText(firstSerial)).not.toBeInTheDocument();
  expect(main.getByRole("button", { name: "Copy serial" })).toBeInTheDocument();
});

it("never renders the previous device's details when selecting a different device", async () => {
  const serials = ["SYNTHETIC-FIRST", "SYNTHETIC-SECOND"];
  const devices = ["Test phone A", "Test phone B"].map((model, index) => ({
    id: `USB ${index + 1}`,
    connection: "connected",
    trust: "trusted",
    model,
    backupModes: [],
    measurements: [],
  }));
  ipc.mockImplementation(async (command: string, args?: { deviceId: string }) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "read_device_details") {
      const serial = args?.deviceId === devices[0].id ? serials[0] : serials[1];
      return { properties: [{ key: "serial_number", value: serial, source: "Lockdown" }], components: [] };
    }
    return { connection: "ready", appleService: "running", backups: [], devices };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  const committedText: string[] = [];
  render(
    <Profiler id="desktop" onRender={() => {
      const selected = document.querySelector('button[aria-label="Test phone B"][aria-pressed="true"]');
      if (selected) committedText.push(document.getElementById("main-content")?.textContent ?? "");
    }}>
      <DesktopAppRoot />
    </Profiler>,
  );

  expect(await screen.findByText(serials[0])).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Test phone B" }));
  expect(await screen.findByText(serials[1])).toBeInTheDocument();
  expect(committedText.some(text => text.includes(serials[1]))).toBe(true);
  expect(committedText.some(text => text.includes(serials[0]))).toBe(false);
});

it("renders storage bar when details include storage and hides it when absent", async () => {
  let withStorage = true;
  ipc.mockImplementation(async (command: string) => {
    if (command === "desktop_status") return baseInfo;
    if (command === "read_device_details") {
      return withStorage
        ? {
            properties: [{ key: "device_name", value: "Test Phone", source: "Lockdown" }],
            components: [],
            storage: {
              totalDiskBytes: 64_000_000_000,
              dataCapacityBytes: 50_000_000_000,
              dataAvailableBytes: 20_000_000_000,
              systemCapacityBytes: 14_000_000_000,
              systemAvailableBytes: 2_000_000_000,
              source: "Lockdown / com.apple.disk_usage",
            },
          }
        : {
            properties: [{ key: "device_name", value: "Test Phone", source: "Lockdown" }],
            components: [],
          };
    }
    return {
      connection: "ready",
      appleService: "running",
      backups: [],
      devices: [
        {
          id: "USB 1",
          connection: "connected",
          trust: "trusted",
          model: "iPhone15,2",
          osVersion: "18.7",
          backupModes: ["full"],
          measurements: [],
        },
      ],
    };
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const { unmount } = render(<DesktopAppRoot />);
  expect(await screen.findByRole("heading", { name: "Device storage" })).toBeInTheDocument();
  unmount();

  withStorage = false;
  render(<DesktopAppRoot />);
  expect(await screen.findByRole("heading", { name: "Test Phone" })).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Device storage" })).not.toBeInTheDocument();
});

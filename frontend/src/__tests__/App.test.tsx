// SPDX-License-Identifier: GPL-3.0-or-later

import { StrictMode } from "react";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { createMockBackend } from "../../../shared/frontend/mock.ts";
import { App } from "../App.tsx";
import { DevAppRoot } from "../DevAppRoot.tsx";
import type { SimulationController } from "../backend/context.tsx";

describe("AEiOU formal frontend", () => {
  it("starts the first backup under StrictMode and keeps it when playback changes", async () => {
    window.localStorage.setItem("aeiou.locale", "en");
    try {
      const user = userEvent.setup();
      render(<StrictMode><DevAppRoot /></StrictMode>);
      await user.click(screen.getByRole("button", { name: "Start Full Backup" }));
      expect(await screen.findByText("sim-backup-1")).toBeInTheDocument();
      await user.click(screen.getByRole("radio", { name: "Manual" }));
      expect(screen.getByText("sim-backup-1")).toBeInTheDocument();
      expect(screen.queryByText("Backend service is currently unavailable.")).not.toBeInTheDocument();
    } finally {
      window.localStorage.removeItem("aeiou.locale");
    }
  });

  it("reports clipboard errors without reporting a successful copy", async () => {
    const session = createMockBackend({ stepIntervalMs: null });
    const user = userEvent.setup();
    const failingClipboard = vi.spyOn(navigator.clipboard, "writeText")
      .mockRejectedValueOnce(new Error("Clipboard is locked"));
    try {
      render(<App backend={session.backend} initialLocale="en" />);
      await user.click(screen.getByRole("button", { name: "About AEiOU" }));
      await user.click(screen.getByRole("button", { name: "Copy diagnostic info" }));
      expect(await screen.findByText("Couldn’t copy the information. Try again.")).toBeInTheDocument();
      expect(screen.queryByText("Copied diagnostic info")).not.toBeInTheDocument();
    } finally {
      failingClipboard.mockRestore();
      session.dispose();
    }
  });

  it("renders multi-device ready state, zero native <select>, and shows disabled backup reason on untrusted phone", async () => {
    const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
    const user = userEvent.setup();
    const { container } = render(<App backend={session.backend} initialLocale="en" />);

    expect(container.querySelectorAll("select").length).toBe(0);
    expect(screen.getByText("Simulated")).toBeInTheDocument();
    expect(screen.getAllByText("Simulated iPad").length).toBeGreaterThan(0);

    // Switch to untrusted phone
    await user.click(screen.getByRole("button", { name: /Unknown model/i }));
    expect(screen.getByText("Trust this computer on the device")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Start Full Backup/i })).toBeDisabled();
    expect(
      screen.getByText("Trust this computer on the device before starting a backup."),
    ).toBeInTheDocument();

    session.dispose();
  });

  it("handles empty and disconnected stale states accurately", () => {
    const emptySession = createMockBackend({ scenario: "empty", stepIntervalMs: null });
    const { unmount } = render(<App backend={emptySession.backend} initialLocale="en" />);
    expect(screen.getAllByText("No iOS / iPadOS devices detected").length).toBeGreaterThan(0);
    unmount();
    emptySession.dispose();

    const discSession = createMockBackend({ scenario: "disconnected", stepIntervalMs: null });
    render(<App backend={discSession.backend} initialLocale="en" />);
    expect(screen.getByText("Device disconnected")).toBeInTheDocument();
    expect(screen.getByText(/72% \(Last reading\)/)).toBeInTheDocument();
    discSession.dispose();
  });

  it("separates all four power domains, marks 0 W as Valid zero, and supports empty-filter reset", async () => {
    const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
    const user = userEvent.setup();
    render(<App backend={session.backend} initialLocale="en" />);

    await user.click(screen.getByRole("button", { name: "Diagnostics & Power" }));

    const portOutput = document.querySelector('[data-measurement-kind="usb_port_output_power_w"]')!;
    expect(within(portOutput as HTMLElement).getAllByText("Unavailable").length).toBeGreaterThanOrEqual(1);

    const deviceInput = document.querySelector('[data-measurement-kind="usb_device_input_power_w"]')!;
    expect(within(deviceInput as HTMLElement).getAllByText("Unavailable").length).toBeGreaterThanOrEqual(1);

    const pdLimit = document.querySelector('[data-measurement-kind="usb_pd_negotiated_limit_w"]')!;
    expect(within(pdLimit as HTMLElement).getByText("9 W")).toBeInTheDocument();

    const batteryNet = document.querySelector('[data-measurement-kind="battery_net_power_w"]')!;
    expect(within(batteryNet as HTMLElement).getByText("0 W")).toBeInTheDocument();
    expect(within(batteryNet as HTMLElement).getByText("Available")).toBeInTheDocument();

    // Filter to non-existent string and reset
    const searchInput = screen.getByPlaceholderText("Filter by label or field key...");
    await user.type(searchInput, "nonexistent_metric");
    expect(screen.getByText("No diagnostic fields match the current filters")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Reset filters" }));
    expect(screen.getByText("Showing 6 / 6")).toBeInTheDocument();

    session.dispose();
  });

  it("runs deterministic full backup lifecycle and locks cancellation during committing", async () => {
    const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
    const user = userEvent.setup();
    render(<App backend={session.backend} initialLocale="en" />);

    await user.click(screen.getByRole("button", { name: "Backups" }));
    await user.click(screen.getByRole("button", { name: "Full Backup" }));

    await waitFor(() => expect(screen.getByText("sim-backup-1")).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Cancel task" })).toBeEnabled();

    act(() => session.advance()); // transferring 4 MB
    act(() => session.advance()); // transferring 8 MB
    act(() => session.advance()); // committing (canCancel = false)

    expect(screen.getByRole("button", { name: "Cancel task" })).toBeDisabled();
    expect(screen.getByText("Finalizing backup — cannot cancel now")).toBeInTheDocument();

    act(() => session.advance()); // verifying
    act(() => session.advance()); // completed

    expect(screen.getAllByText("Completed").length).toBeGreaterThan(0);
    session.dispose();
  });

  it("supports incremental backup unknown totals, custom ConfirmDialog cancellation, and disconnect failure", async () => {
    const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
    const user = userEvent.setup();
    render(<App backend={session.backend} initialLocale="en" />);

    await user.click(screen.getByRole("button", { name: "Backups" }));
    await user.click(screen.getByRole("button", { name: "Incremental Backup" }));

    await waitFor(() => expect(screen.getByText(/Total size unknown/)).toBeInTheDocument());

    await user.click(screen.getByRole("button", { name: "Cancel task" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Cancel backup" }));

    await waitFor(() => expect(screen.getByText("Cancelled")).toBeInTheDocument());

    // Start another backup and simulate disconnect
    await user.click(screen.getByRole("button", { name: "Full Backup" }));
    await waitFor(() => expect(screen.getByText("sim-backup-2")).toBeInTheDocument());
    act(() => session.setDeviceConnected("sim-tablet", false));

    expect(screen.getByText(/Device disconnected\. \(device_disconnected\)/)).toBeInTheDocument();
    session.dispose();
  });

  it("renders zh-CN Settings without English Protected leaks, supports Up navigation in DirectoryPicker, collapsible SimulationHarness, and About GPLv3 modal", async () => {
    const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
    const simulation: SimulationController = {
      scenario: "ready",
      setScenario: () => {},
      autoStep: false,
      setAutoStep: () => {},
      advance: session.advance,
      setDeviceConnected: session.setDeviceConnected,
    };
    const user = userEvent.setup();
    render(<App backend={session.backend} simulation={simulation} initialLocale="zh-CN" />);

    // Collapse & expand SimulationHarness from topbar pill
    expect(screen.getByRole("region", { name: "开发模拟控制台" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "展开或收起开发模拟控制台" }));
    expect(screen.queryByRole("region", { name: "开发模拟控制台" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "展开或收起开发模拟控制台" }));
    expect(screen.getByRole("region", { name: "开发模拟控制台" })).toBeInTheDocument();

    // Check zh-CN Settings has zero hardcoded "Protected" English leak
    await user.click(screen.getByRole("button", { name: "设置与存储" }));
    expect(screen.queryByText(/^Protected$/)).not.toBeInTheDocument();
    expect(screen.getByText("已验证备份、恢复索引与设置")).toBeInTheDocument();

    // Open Backups -> custom DirectoryPickerDialog with Up navigation
    await user.click(screen.getByRole("button", { name: "备份管理" }));
    await user.click(screen.getByRole("button", { name: "选择目录" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "返回上级" })); // AEiOU/data
    await user.click(screen.getByRole("button", { name: "返回上级" })); // AEiOU
    await user.click(screen.getByRole("button", { name: "返回上级" })); // root list
    await user.click(screen.getByRole("option", { name: /D:\/External-Backups/i }));
    await user.click(screen.getByRole("button", { name: "选择此目录" }));
    expect(screen.getByText("D:/External-Backups")).toBeInTheDocument();

    // Switch language via topbar custom SegmentedControl
    await user.click(screen.getByRole("radio", { name: "EN" }));
    expect(screen.getByRole("button", { name: "About AEiOU" })).toBeInTheDocument();

    // Check About view (SPEC 9.5)
    await user.click(screen.getByRole("button", { name: "About AEiOU" }));
    const devLink = screen.getByRole("link", { name: "KamiyaShizumi" });
    expect(devLink).toHaveAttribute("href", "https://github.com/KamiyaShizumi");
    expect(screen.getByText("GPL-3.0-or-later")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "View full GPLv3 license" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText(/GNU GENERAL PUBLIC LICENSE/)).toBeInTheDocument();

    session.dispose();
  });
});

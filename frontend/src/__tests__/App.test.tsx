// SPDX-License-Identifier: GPL-3.0-or-later

import { StrictMode, act } from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockBackend } from "../../../shared/frontend/mock.ts";
import { App } from "../App.tsx";
import { DevAppRoot } from "../DevAppRoot.tsx";

afterEach(() => {
  vi.restoreAllMocks();
  window.localStorage.removeItem("aeiou.locale");
  window.localStorage.removeItem("aeiou.theme");
});

it("uses zero native <select> elements and renders custom Listbox", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} simulation={{
      scenario: "ready",
      setScenario: vi.fn(),
      autoStep: false,
      setAutoStep: vi.fn(),
      advance: session.advance,
      setDeviceConnected: session.setDeviceConnected,
    }} initialLocale="zh-CN" initialTheme="light" />);

    expect(document.querySelectorAll("select").length).toBe(0);
    const trigger = screen.getByRole("button", { name: "场景" });
    await user.click(trigger);
    expect(screen.getByRole("listbox")).toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("disables backup with reason when selecting untrusted phone", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    await user.click(screen.getByRole("button", { name: "备份" }));
    expect(screen.getByRole("button", { name: "开始完整备份" })).toBeEnabled();

    const phoneBtns = screen.getAllByRole("button", { name: "未识别型号" });
    await user.click(phoneBtns[0]);
    expect(screen.getByRole("button", { name: "开始完整备份" })).toBeDisabled();
    expect(screen.getByText("请先在设备上解锁并轻点信任此电脑。")).toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("shows empty state and disconnected stale readings with last-reading marker", () => {
  const empty = createMockBackend({ scenario: "empty", stepIntervalMs: null });
  const { unmount } = render(<App backend={empty.backend} initialLocale="zh-CN" initialTheme="light" />);
  expect(screen.getByRole("heading", { name: "连接 iPhone 或 iPad" })).toBeInTheDocument();
  unmount();
  empty.dispose();

  const disc = createMockBackend({ scenario: "disconnected", stepIntervalMs: null });
  render(<App backend={disc.backend} initialLocale="zh-CN" initialTheme="light" />);
  expect(screen.getByText("上次读数")).toBeInTheDocument();
  expect(screen.getByText("已断开")).toBeInTheDocument();
  disc.dispose();
});

it("renders all four power domains separately with 0 W and Not reported preserved", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    await user.click(screen.getByRole("button", { name: "供电与诊断" }));

    expect(screen.getByText("这几项来自不同测量点，不能互相换算。")).toBeInTheDocument();
    expect(screen.getAllByText("0 W").length).toBeGreaterThanOrEqual(1);
    expect(screen.getAllByText("未报告").length).toBeGreaterThanOrEqual(2);
    expect(screen.getByText(/PD 协商上限: 9 W/)).toBeInTheDocument();

    const filterInput = screen.getByPlaceholderText("按指标名称或状态筛选");
    await user.type(filterInput, "nonexistent-metric");
    expect(screen.getByText("没有匹配项")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "清除筛选" }));
    expect(screen.queryByText("没有匹配项")).not.toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("runs full backup lifecycle and locks cancellation during committing", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    await user.click(screen.getByRole("button", { name: "备份" }));
    await user.click(screen.getByRole("button", { name: "开始完整备份" }));

    expect(await screen.findByText("准备中")).toBeInTheDocument();
    act(() => { session.advance(); });
    expect(screen.getByText("传输中")).toBeInTheDocument();
    act(() => { session.advance(); });
    act(() => { session.advance(); });
    expect(screen.getByText("提交中")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "取消备份" })).toBeDisabled();
    expect(screen.getByText("正在写入备份，此阶段不能取消")).toBeInTheDocument();

    act(() => { session.advance(); });
    expect(screen.getByText("校验中")).toBeInTheDocument();
    act(() => { session.advance(); });
    expect(screen.getByText("已完成")).toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("supports incremental unknown total, ConfirmDialog cancel-keep, and disconnect failure", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    await user.click(screen.getByRole("button", { name: "备份" }));
    await user.click(screen.getByRole("radio", { name: /增量备份/ }));
    await user.click(screen.getByRole("button", { name: "开始增量备份" }));

    expect(await screen.findByText(/总量未知/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "取消备份" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "继续备份" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByText("准备中")).toBeInTheDocument();

    act(() => { session.setDeviceConnected("sim-tablet", false); });
    expect(screen.getByText("失败")).toBeInTheDocument();
    expect(screen.getByText(/设备在传输过程中断开连接/)).toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("switches language between zh-CN and en and persists to localStorage", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    await user.click(screen.getByRole("button", { name: "设置" }));
    await user.click(screen.getByRole("radio", { name: "English" }));

    expect(screen.getByRole("heading", { name: "Settings" })).toBeInTheDocument();
    expect(window.localStorage.getItem("aeiou.locale")).toBe("en");
  } finally {
    session.dispose();
  }
});

it("opens About GPLv3 dialog and closes it with Escape", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  const user = userEvent.setup();
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    await user.click(screen.getByRole("button", { name: "关于" }));
    await user.click(screen.getByRole("button", { name: "查看许可证全文" }));

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText(/GNU GENERAL PUBLIC LICENSE/)).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("renders mock device details fact list and storage bar on Overview", async () => {
  const session = createMockBackend({ scenario: "ready", stepIntervalMs: null });
  try {
    render(<App backend={session.backend} initialLocale="zh-CN" initialTheme="light" />);
    expect(await screen.findByText("SIMTAB000001")).toBeInTheDocument();
    expect(screen.getByText("iPad14,3")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "设备存储" })).toBeInTheDocument();
    expect(screen.getByText("92%（估算）")).toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

it("keeps active backup when toggling auto/manual playback under StrictMode", async () => {
  const user = userEvent.setup();
  render(<StrictMode><DevAppRoot /></StrictMode>);

  await user.click(await screen.findByRole("button", { name: "备份" }));
  await user.click(screen.getByRole("button", { name: "开始完整备份" }));
  expect(await screen.findByText(/进行中的任务/)).toBeInTheDocument();

  await user.click(screen.getByRole("radio", { name: "手动" }));
  await waitFor(() => {
    expect(screen.getByRole("button", { name: "步进一次" })).toBeInTheDocument();
  });
  expect(screen.queryByText("当前没有正在执行的备份任务。")).not.toBeInTheDocument();
});

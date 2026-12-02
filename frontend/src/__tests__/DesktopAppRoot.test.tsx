// SPDX-License-Identifier: GPL-3.0-or-later

import { StrictMode } from "react";
import { render, screen } from "@testing-library/react";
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
  ipc.mockResolvedValue({
    appleService: "running",
    dataDir: "D:\\AEiOU\\data",
    webviewVersion: "151.0.4129.72",
    smokeTest: false,
  });
  window.localStorage.setItem("aeiou.locale", "en");
  const user = userEvent.setup();
  render(<StrictMode><DesktopAppRoot /></StrictMode>);

  expect(await screen.findByText("Apple Mobile Device Service Running")).toBeInTheDocument();
  expect(ipc).toHaveBeenCalledWith("desktop_status");
  expect(screen.queryByText("Simulated iPad")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Start Full Backup" })).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Settings & Storage" }));
  expect(screen.getByText("D:\\AEiOU\\data")).toBeInTheDocument();
  expect(screen.queryByText(/12\.4 MB/)).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "About AEiOU" }));
  expect(screen.getByText("151.0.4129.72")).toBeInTheDocument();
});

it("keeps the native entry on failure without switching to simulated devices", async () => {
  ipc.mockRejectedValue(new Error("IPC unavailable"));
  window.localStorage.setItem("aeiou.locale", "en");
  render(<DesktopAppRoot />);
  expect(await screen.findByRole("heading", { name: "The desktop service is unavailable" })).toBeInTheDocument();
  expect(screen.queryByText("Simulated iPad")).not.toBeInTheDocument();
});

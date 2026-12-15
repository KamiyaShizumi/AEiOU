// SPDX-License-Identifier: GPL-3.0-or-later
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdtemp, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const audit = path.resolve(process.argv[2] ?? "build/audit/AEiOU-usb-diagnostics");
const artifact = path.join(audit, "AEiOU-Unpack-x64", "AEiOU.exe");
const metadata = JSON.parse(await readFile(path.join(audit, "AEiOU-Unpack-x64", "build.json"), "utf8"));
assert.equal(createHash("sha256").update(await readFile(artifact)).digest("hex"), metadata.sha256);

async function withApp(scenario, run) {
  const scratch = await mkdtemp(path.join(process.cwd(), ".work", "workflow-expansion", "usb-"));
  const executable = path.join(scratch, "AEiOU.exe");
  await copyFile(artifact, executable);
  const data = path.join(scratch, "workflow-audit");
  const profile = path.join(data, "webview", "EBWebView");
  const child = spawn(executable, [`--workflow-audit=${scenario}`], {
    cwd: scratch,
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1" },
    stdio: "ignore",
    windowsHide: true,
  });
  let childError;
  child.on("error", error => { childError = error; });

  async function until(read, error, deadline = 12_000) {
    const expires = Date.now() + deadline;
    do {
      if (childError) throw childError;
      if (child.exitCode !== null) throw new Error(`Candidate exited early with ${child.exitCode}.`);
      const value = await read();
      if (value) return value;
      await delay(45);
    } while (Date.now() < expires);
    throw new Error(error);
  }

  let socket;
  try {
    const port = await until(async () => {
      const data = await readFile(path.join(profile, "DevToolsActivePort"), "utf8").catch(() => "");
      const match = /^([1-9]\d{1,4})\s/.exec(data);
      return match && Number(match[1]) <= 65535 ? Number(match[1]) : undefined;
    }, "The isolated WebView2 profile did not expose its audit port.");
    const endpoint = await until(async () => {
      const records = await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(1000) })
        .then(response => response.json()).catch(() => []);
      return records.find(record => record.type === "page" &&
        /^(?:https?:\/\/tauri\.localhost|tauri:\/\/localhost)(?:\/|$)/.test(record.url));
    }, "The candidate's WebView2 page was not available.");
    const url = new URL(endpoint.webSocketDebuggerUrl);
    assert.equal(url.protocol, "ws:");
    assert.equal(Number(url.port), port);
    assert.ok(["127.0.0.1", "localhost"].includes(url.hostname));
    socket = new WebSocket(url);
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", reject, { once: true });
    });
    let next = 0;
    const awaiting = new Map();
    socket.addEventListener("message", ({ data }) => {
      const response = JSON.parse(data);
      awaiting.get(response.id)?.(response);
    });
    function cdp(method, params = {}) {
      return new Promise((resolve, reject) => {
        const id = ++next;
        const timer = setTimeout(() => {
          awaiting.delete(id);
          reject(new Error(`WebView2 did not complete ${method}.`));
        }, 7_000);
        awaiting.set(id, response => {
          clearTimeout(timer);
          awaiting.delete(id);
          if (response.error) reject(new Error(response.error.message));
          else resolve(response.result);
        });
        socket.send(JSON.stringify({ id, method, params }));
      });
    }
    const evaluate = async expression => {
      const { result, exceptionDetails } = await cdp("Runtime.evaluate", { expression, returnByValue: true });
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    };
    const waitForText = value => until(() => evaluate(`document.body?.innerText.includes(${JSON.stringify(value)})`),
      `Missing synthetic UI feedback: ${value}`);
    const clickButton = label => until(() => evaluate(`(() => {
      const button = Array.from(document.querySelectorAll("button")).find(
        button => (button.getAttribute("aria-label") ?? button.textContent.trim()) === ${JSON.stringify(label)});
      if (!button || button.disabled) return false;
      button.click();
      return true;
    })()`), "Expected enabled audit button: " + label);
    const disabled = label => evaluate(`Array.from(document.querySelectorAll("main button")).find(
      button => button.textContent.trim() === ${JSON.stringify(label)})?.disabled === true`);
    async function screenshot(name) {
      const visible = await evaluate("document.body.innerText");
      assert.doesNotMatch(visible, /[A-Za-z]:[\\/]|fixture-app-|synthetic-field-not-for-display/);
      const shot = await cdp("Page.captureScreenshot", { format: "png", fromSurface: true });
      await writeFile(path.join(audit, name), Buffer.from(shot.data, "base64"));
    }
    await run({ evaluate, waitForText, clickButton, disabled, screenshot, cdp, until, data, pid: child.pid });
  } finally {
    if (socket?.readyState === WebSocket.OPEN) {
      const closed = new Promise(resolve => socket.addEventListener("close", resolve, { once: true }));
      socket.close();
      await Promise.race([closed, delay(500)]);
    }
    if (child.exitCode === null && child.pid) {
      const exited = new Promise(resolve => child.once("exit", resolve));
      child.kill();
      await exited;
    }
  }
}


const section = "USB 连接诊断";
const action = "检查 USB 连接";
const trace = [];

await withApp("empty", async ({ clickButton, waitForText, disabled }) => {
  await clickButton("供电与诊断");
  await waitForText(section);
  await waitForText("无所选设备");
  assert.equal(await disabled(action), true);
  trace.push("No device: status displayed and the check button was disabled.");
});

await withApp("links", async ({ clickButton, waitForText, disabled, evaluate, screenshot, data, pid, until }) => {
  const findings = () => evaluate(`Object.fromEntries(Array.from(document.querySelectorAll(
    'section[aria-label="USB 连接诊断"] .fact-row'), row => [
      row.querySelector("dt").textContent, row.querySelector("dd span").textContent]))`);
  await waitForText("Synthetic USB 2");
  await clickButton("供电与诊断");
  await waitForText("合成验收");
  assert.deepEqual(await findings(), { "设备连接状态": "已连接" });
  await clickButton(action);
  await waitForText("高速（480 Mb/s）");
  assert.deepEqual(await findings(), {
    "设备连接状态": "已连接",
    "本次协商速率": "高速（480 Mb/s）",
    "设备报告的速率能力": "SuperSpeed（至少 5 Gb/s）",
    "集线器端口类型": "USB-C",
    "集线器端口协议": "报告支持 USB 3.x",
  });
  await screenshot("windows-usb-diagnostics.png");
  trace.push("Windows UI: a High Speed connection, a separate SuperSpeed device capability, an explicit USB-C flag, and USB 3.x port protocol.");

  const helper = await readFile(path.join(process.cwd(), ".work", "workflow-expansion", "operate-diagnostics-save.ps1"), "utf8");
  assert.ok(Number.isSafeInteger(pid) && pid > 0);
  const command = "& {\n" + helper.replace(/^\uFEFF/, "") + "\n} -CandidatePid " + pid
    + " -Operation choose -Name Synthetic-USB-Diagnostics.txt";
  await clickButton("保存脱敏诊断报告…");
  await promisify(execFile)("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand",
    Buffer.from(command, "utf16le").toString("base64")], { windowsHide: true, timeout: 20_000 });
  await waitForText("已保存诊断报告 Synthetic-USB-Diagnostics.txt");
  const report = await readFile(path.join(data, "synthetic-exports", "Synthetic-USB-Diagnostics.txt"), "utf8");
  assert.match(report, /USB 协商速率 +480 Mb\/s/);
  assert.match(report, /设备报告的速率能力 +SuperSpeed/);
  assert.match(report, /集线器端口类型 +USB-C/);
  assert.doesNotMatch(report, /Synthetic USB 2|fixture-link-|[A-Za-z]:[\\/]|序列号/);
  await writeFile(path.join(audit, "synthetic-usb-diagnostics.txt"), report, "utf8");
  trace.push("Native save dialog: redacted TXT included the negotiated speed, capability and connector.");

  await clickButton(action);
  await waitForText("正在检查 USB 连接");
  await clickButton("Synthetic SuperSpeed");
  await until(() => evaluate(`document.querySelector('button[aria-label="Synthetic SuperSpeed"]')?.getAttribute("aria-pressed") === "true"`),
    "Synthetic SuperSpeed was not selected.");
  assert.deepEqual(await findings(), { "设备连接状态": "已连接" });
  await clickButton(action);
  await waitForText("SuperSpeedPlus（至少 10 Gb/s）");
  await delay(900);
  assert.deepEqual(await findings(), {
    "设备连接状态": "已连接",
    "本次协商速率": "SuperSpeed（至少 5 Gb/s）",
    "设备报告的速率能力": "SuperSpeedPlus（至少 10 Gb/s）",
    "集线器端口类型": "无法识别",
    "集线器端口协议": "报告支持 USB 3.x",
  });
  trace.push("Device switch: a late USB 2 response did not replace the SuperSpeed result. An unmarked connector stayed unknown.");

  await clickButton("Synthetic Link Unknown");
  await clickButton(action);
  await waitForText("Windows 无法确认当前协商速率");
  assert.deepEqual(await findings(), {
    "设备连接状态": "已连接",
    "本次协商速率": "无法识别",
    "设备报告的速率能力": "无法识别",
    "集线器端口类型": "USB-C",
    "集线器端口协议": "无法识别",
  });
  await clickButton("Synthetic Link Offline");
  await waitForText("设备已断开连接");
  assert.deepEqual(await findings(), { "设备连接状态": "已断开" });
  assert.equal(await disabled(action), true);
  trace.push("Partial results: a confirmed connector remained visible without a speed. Disconnected device had no retained readings.");
});

await writeFile(path.join(audit, "native-usb-diagnostics.log"), trace.join("\n") + "\n");
process.stdout.write(trace.join("\n") + "\n");

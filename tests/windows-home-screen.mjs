// SPDX-License-Identifier: GPL-3.0-or-later
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdtemp, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const audit = path.resolve(process.argv[2] ?? "build/audit/AEiOU-home-screen");
const artifact = path.join(audit, "AEiOU-Unpack-x64", "AEiOU.exe");
const metadata = JSON.parse(await readFile(path.join(audit, "AEiOU-Unpack-x64", "build.json"), "utf8"));
assert.equal(createHash("sha256").update(await readFile(artifact)).digest("hex"), metadata.sha256);

async function withApp(scenario, run) {
  const scratch = await mkdtemp(path.join(process.cwd(), ".work", "workflow-expansion", "home-"));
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
    const openDetails = label => until(() => evaluate(`(() => {
      const item = Array.from(document.querySelectorAll("main summary")).find(
        node => node.textContent.trim() === ${JSON.stringify(label)});
      if (!item) return false;
      if (!item.parentElement.open) item.click();
      return item.parentElement.open;
    })()`), "Expected layout group: " + label);
    async function screenshot(name) {
      const visible = await evaluate("document.body.innerText");
      assert.doesNotMatch(visible, /[A-Za-z]:[\\/]|fixture-app-|synthetic-field-not-for-display/);
      const shot = await cdp("Page.captureScreenshot", { format: "png", fromSurface: true });
      await writeFile(path.join(audit, name), Buffer.from(shot.data, "base64"));
    }
    await run({ evaluate, waitForText, clickButton, disabled, openDetails, screenshot, cdp, until });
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

const layout = "读取主屏幕布局";
const readApps = "读取应用列表";
const trace = [];
await withApp("apps-empty", async ({ waitForText, clickButton, disabled }) => {
  await clickButton("已安装应用");
  await waitForText("合成验收");
  assert.equal(await disabled(layout), true);
  assert.equal(await disabled(readApps), true);
  await waitForText("请先选择一台已连接的设备");
  trace.push("No device: both reads disabled with the selection prompt.");
});

await withApp("apps", async ({ evaluate, waitForText, clickButton, disabled, openDetails, screenshot, cdp, until }) => {
  await waitForText("Synthetic Apps A");
  await clickButton("已安装应用");
  await clickButton(layout);
  await waitForText("已读取 Dock 和 3 页主屏幕。");
  await openDetails("主屏幕第 1 页");
  await openDetails("Synthetic Folder（文件夹，2 页）");
  await openDetails("文件夹第 1 页");
  await openDetails("文件夹第 2 页");
  await openDetails("主屏幕第 2 页");
  await openDetails("主屏幕第 3 页");

  const lists = await evaluate(`Array.from(document.querySelectorAll("section[aria-labelledby=home-screen-title] ol"))
    .map(list => Array.from(list.children, row => row.querySelector("summary, span")?.textContent))`);
  assert.deepEqual(lists, [
    ["Synthetic Atlas", "空槽", "无法识别的图标"],
    ["空槽", "Synthetic Folder（文件夹，2 页）", "Synthetic Atlas"],
    ["Synthetic Atlas", "空槽", "Synthetic Notes"],
    ["无法识别的图标", "Synthetic Unlisted"],
    ["Synthetic Atlas"],
  ]);
  await waitForText("此页没有条目。");
  await waitForText("synthetic-unknown-entry");
  assert.equal(await evaluate(`Array.from(document.querySelectorAll("section[aria-labelledby=home-screen-title] dd"))
    .filter(node => node.textContent === "1.2.3").length`), 4);
  await evaluate(`document.querySelector('section[aria-labelledby=home-screen-title] details details').scrollIntoView({ block: "center" })`);
  await screenshot("windows-home-screen.png");
  trace.push("Layout: 3 Home Screen pages plus Dock, both folder subpages, a returned empty page, explicit gaps and a repeated app. Verified unmatched and unrecognized entries, and the version joined from simulated Installation Proxy.");

  const tableRows = 'Array.from(document.querySelectorAll("main tbody tr"))';
  const rows = () => evaluate(tableRows + '.map(row => Array.from(row.cells, cell => cell.textContent))');
  await clickButton(readApps);
  await waitForText("显示 2 / 2 个用户应用");
  assert.deepEqual(await rows(), [
    ["Synthetic Atlas", "1.2.3", "org.example.synthetic.atlas"],
    ["Synthetic Notes", "—", "org.example.synthetic.notes"],
  ]);
  const input = 'document.querySelector("main input[type=search]")';
  await evaluate(input + '.focus()');
  await cdp("Input.insertText", { text: "ATLAS" });
  await waitForText("显示 1 / 2 个用户应用");
  assert.equal((await rows())[0][0], "Synthetic Atlas");
  await evaluate(input + '.select()');
  await cdp("Input.insertText", { text: "org.example.synthetic.notes" });
  await until(async () => (await rows())[0]?.[0] === "Synthetic Notes", "Bundle ID search failed.");
  trace.push("Installed Apps regression: explicit read, search by name and Bundle ID, version present and missing.");

  await clickButton(layout);
  await waitForText("正在读取主屏幕布局");
  await clickButton("Synthetic Apps B");
  await clickButton(layout);
  await waitForText("已读取 Dock 和 1 页主屏幕。");
  await openDetails("主屏幕第 1 页");
  await waitForText("Synthetic Clock");
  await clickButton(readApps);
  await waitForText("显示 1 / 1 个用户应用");
  await delay(1250);
  assert.deepEqual(await rows(), [["Synthetic Clock", "42", "org.example.synthetic.clock"]]);
  assert.equal(await evaluate('document.body.innerText.includes("Synthetic Atlas")'), false);
  trace.push("Device switch: a late A reply could not replace B's layout or app list.");

  await clickButton("Synthetic App Needs Trust");
  await waitForText("轻点信任此电脑");
  assert.equal(await disabled(layout), true);
  assert.equal(await disabled(readApps), true);
  await clickButton("Synthetic App Offline");
  await waitForText("设备已断开连接");
  assert.equal(await disabled(layout), true);
  await clickButton("Synthetic App Failure");
  await clickButton(layout);
  await waitForText("设备拒绝读取主屏幕布局");
  assert.deepEqual(await rows(), []);
  await clickButton(readApps);
  await waitForText("设备未提供应用列表");

  await clickButton("Synthetic Layout Only");
  await clickButton(layout);
  await waitForText("无法读取应用详情。仍可查看布局");
  await waitForText("Synthetic Standalone");
  assert.equal(await evaluate('document.body.innerText.includes("Synthetic Clock")'), false);
  trace.push("Pending trust, disconnection and service refusal showed distinct states. The layout remained available when Installation Proxy metadata was unavailable.");
});
await writeFile(path.join(audit, "native-home-screen.log"), trace.join("\n") + "\n");
process.stdout.write(trace.join("\n") + "\n");

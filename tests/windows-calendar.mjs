// SPDX-License-Identifier: GPL-3.0-or-later
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import {
  copyFile,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rm,
  writeFile,
} from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

const PASSWORD = "AEiOU-only-synthetic";

const projectRoot = process.cwd();
const auditDir = path.join(projectRoot, "build", "audit", "AEiOU-calendar");
const closingDir = path.join(projectRoot, "build", "audit", "AEiOU-backup-library", "closing-audit");
const metadata = JSON.parse(await readFile(path.join(auditDir, "AEiOU-Unpack-x64", "build.json"), "utf8"));
const baselineExe = path.join(auditDir, "AEiOU-Unpack-x64", "AEiOU.exe");
const pickerScript = path.join(closingDir, "operate-picker.ps1");
const fixtureGen = path.join(import.meta.dirname, "../src-tauri/fixtures/calendar/generate.py");

async function streamSha256(filePath) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(filePath)) {
    hash.update(chunk);
  }
  return hash.digest("hex");
}

async function snapshotTree(root) {
  const entries = await readdir(root, { recursive: true, withFileTypes: true });
  const files = entries
    .filter((e) => e.isFile())
    .map((e) => path.join(e.parentPath, e.name))
    .sort();
  const result = [];
  for (const file of files) {
    result.push([path.relative(root, file), await streamSha256(file)]);
  }
  return result;
}

async function until(fn, errorMessage, deadlineMs = 20_000, stepMs = 45) {
  const expires = Date.now() + deadlineMs;
  while (Date.now() < expires) {
    const val = await fn();
    if (val) return val;
    await delay(stepMs);
  }
  throw new Error(errorMessage);
}

async function launchIsolatedCandidate(isolatedDir) {
  const exePath = path.join(isolatedDir, "AEiOU.exe");
  const dataDir = path.join(isolatedDir, "workflow-audit");
  const profileDir = path.join(dataDir, "webview", "EBWebView");
  await rm(path.join(profileDir, "DevToolsActivePort"), { force: true }).catch(() => {});

  const child = spawn(exePath, ["--workflow-audit=encrypted"], {
    cwd: isolatedDir,
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
        "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1",
    },
    stdio: "ignore",
    windowsHide: true,
  });

  let childError = null;
  child.on("error", (err) => {
    childError = err;
  });

  try {
    const port = await until(async () => {
      if (childError) throw childError;
      if (child.exitCode !== null) throw new Error(`Candidate exited early (${child.exitCode})`);
      const raw = await readFile(path.join(profileDir, "DevToolsActivePort"), "utf8").catch(() => "");
      const m = /^([1-9]\d{1,4})\s/.exec(raw);
      return m && Number(m[1]) <= 65535 ? Number(m[1]) : null;
    }, "Isolated WebView2 DevToolsActivePort not found");

    const endpoint = await until(async () => {
      const list = await fetch(`http://127.0.0.1:${port}/json/list`, {
        signal: AbortSignal.timeout(1000),
      })
        .then((r) => r.json())
        .catch(() => []);
      return list.find(
        (r) =>
          r.type === "page" &&
          /^(?:https?:\/\/tauri\.localhost|tauri:\/\/localhost)(?:\/|$)/.test(r.url),
      );
    }, "Isolated WebView2 page target not found", 20_000, 100);

    const socket = new WebSocket(endpoint.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", reject, { once: true });
    });

  let nextId = 0;
  const pending = new Map();
  socket.addEventListener("message", ({ data }) => {
    const msg = JSON.parse(data);
    pending.get(msg.id)?.(msg);
  });

  function cdp(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = ++nextId;
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`CDP timeout: ${method}`));
      }, 10_000);
      pending.set(id, (res) => {
        clearTimeout(timer);
        pending.delete(id);
        if (res.error) reject(new Error(res.error.message));
        else resolve(res.result);
      });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  async function evaluate(expression) {
    const { result, exceptionDetails } = await cdp("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (exceptionDetails) {
      throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    }
    return result.value;
  }

  async function clickButton(label, scopeExpr = "document") {
    return until(
      () =>
        evaluate(`(() => {
          const root = ${scopeExpr};
          if (!root) return false;
          const btn = Array.from(root.querySelectorAll('button')).find(
            el => (el.getAttribute('aria-label') ?? el.textContent.trim()) === ${JSON.stringify(label)}
          );
          if (!btn || btn.disabled) return false;
          btn.click();
          return true;
        })()`),
      `Button unavailable: ${label}`,
    );
  }

  async function setControl(selector, ariaLabel, value, scopeExpr = "document") {
    return until(
      () =>
        evaluate(`(() => {
          const root = ${scopeExpr};
          if (!root) return false;
          const el = Array.from(root.querySelectorAll(${JSON.stringify(selector)})).find(
            item => (item.getAttribute('aria-label') ?? item.labels?.[0]?.firstChild?.textContent.trim() ?? item.textContent.trim()) === ${JSON.stringify(ariaLabel)}
          );
          if (!el || el.disabled) return false;
          const proto = el instanceof HTMLSelectElement
            ? HTMLSelectElement.prototype
            : HTMLInputElement.prototype;
          Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, ${JSON.stringify(value)});
          el.dispatchEvent(new Event(el instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
          return true;
        })()`),
      `Control unavailable: ${ariaLabel}`,
    );
  }

  async function checkRow(relPath, scopeExpr = "document") {
    return until(
      () =>
        evaluate(`(() => {
          const root = ${scopeExpr};
          if (!root) return false;
          const box = Array.from(root.querySelectorAll('input[type=checkbox]')).find(
            el => el.getAttribute('aria-label') === ${JSON.stringify("选择 " + relPath)}
          );
          if (!box || box.disabled) return false;
          if (!box.checked) box.click();
          return box.checked;
        })()`),
      `Checkbox unavailable: ${relPath}`,
    );
  }

  async function waitText(text, timeoutMs = 15_000) {
    return until(
      () => evaluate(`Boolean(document.body?.innerText.includes(${JSON.stringify(text)}))`),
      `Timed out waiting for body text: ${text}`,
      timeoutMs,
    );
  }

  async function chooseNative(operation, targetName = "unused") {
    const raw = await readFile(pickerScript, "utf8");
    const cmd = `& {\n${raw.replace(/^\uFEFF/, "")}\n} -CandidatePid ${child.pid} -Operation ${operation} -TargetName '${targetName}'`;
    const encoded = Buffer.from(cmd, "utf16le").toString("base64");
    await execFileAsync(
      "powershell.exe",
      ["-NoProfile", "-NonInteractive", "-EncodedCommand", encoded],
      { windowsHide: true, timeout: 25_000 },
    ).catch(error => { throw new Error(`Native picker (${operation}, ${targetName}): ${error.stderr || error.code}`); });
  }

  async function saveNative(operation, name) {
    assert.match(name, /^[a-z-]+\.ics$/);
    const helperPath = path.join(projectRoot, ".work", "workflow-expansion", "operate-diagnostics-save.ps1");
    const raw = await readFile(helperPath, "utf8");
    const script = `& {\n${raw.replace(/^\uFEFF/, "")}\n} -CandidatePid ${child.pid} -Operation ${operation} -Name ${name}`;
    await execFileAsync("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand",
      Buffer.from(script, "utf16le").toString("base64")], { windowsHide: true, timeout: 25_000 })
      .catch(error => { throw new Error(`Save picker (${operation}, ${name}): ${error.stderr || error.code}`); });
  }

  async function gracefulClose() {
    if (socket.readyState === WebSocket.OPEN) {
      const closed = new Promise((r) => socket.addEventListener("close", r, { once: true }));
      socket.close();
      await Promise.race([closed, delay(500)]);
    }
    if (child.exitCode === null && child.signalCode === null && child.pid) {
      const exited = new Promise((r) => child.once("exit", r));
      child.kill();
      await Promise.race([exited, delay(3000)]);
    }
  }

  await waitText(metadata.version);
  await clickButton("备份");

    return {
      cdp,
      evaluate,
      clickButton,
      setControl,
      checkRow,
      waitText,
      chooseNative,
      saveNative,
      gracefulClose,
    };
  } catch (err) {
    if (child.exitCode === null && child.signalCode === null && child.pid) {
      child.kill();
    }
    throw err;
  }
}



async function main() {
  assert.equal(await streamSha256(baselineExe), metadata.sha256);
  const scratch = await mkdtemp(path.join(projectRoot, ".work", "workflow-expansion", "cal-"));
  await copyFile(baselineExe, path.join(scratch, "AEiOU.exe"));
  const data = path.join(scratch, "workflow-audit");
  const backupRoot = path.join(data, "synthetic-backup-folders");
  const output = path.join(data, "synthetic-exports");
  const app = await launchIsolatedCandidate(scratch);
  const scope = `document.querySelector('section[aria-label="备份日历"]')`;
  const encryptedPanel = `document.querySelector('section[aria-label="加密备份"]')`;
  const see = value => until(() => app.evaluate(
    `Boolean(${scope}?.innerText.includes(${JSON.stringify(value)}))`), "Missing calendar feedback: " + value);
  const hit = label => app.clickButton(label, scope);
  const control = (type, label, value) => app.setControl(type, label, value, scope);
  const open = async (name, encrypted) => {
    await app.clickButton(encrypted ? "打开加密备份…" : "打开备份文件夹…");
    await app.chooseNative("choose", name);
  };
  async function unlock() {
    await app.setControl("input[type=password]", "原备份密码", PASSWORD);
    await app.clickButton("解锁备份");
    await app.clickButton("备份日历", encryptedPanel);
  }
  const result = { version: metadata.version, sha256: metadata.sha256, checks: [] };
  try {
    await execFileAsync("python", ["-B", fixtureGen, backupRoot], { windowsHide: true, timeout: 45_000 });
    const names = ["A-Calendar-Plain", "A-Calendar-Encrypted", "A-Calendar-Missing", "A-Calendar-WAL"];
    const sources = names.map(name => path.join(backupRoot, name));
    const before = await Promise.all(sources.map(snapshotTree));

    for (const encrypted of [false, true]) {
      const key = encrypted ? "encrypted" : "plain";
      await open(encrypted ? names[1] : names[0], encrypted);
      if (encrypted) {
        await app.setControl("input[type=password]", "原备份密码", "synthetic-incorrect");
        await app.clickButton("解锁备份");
        await app.waitText("密码不正确");
        await unlock();
      } else {
        await app.clickButton("备份日历");
      }
      await see("共 10 个事件");
      await see("暂不支持此重复规则或改期");
      await see("无法确认事件时间或时区");
      await see("2026-03-08 01:30:00 -05:00");
      await see("2026-03-08 03:30:00 -04:00");
      assert.equal(await app.evaluate(`${scope}.querySelectorAll("tbody input:disabled").length`), 5);

      await control("select", "日历", "2");
      await hit("应用筛选");
      await see("共 3 个事件");
      await control("input[type=date]", "起始日期", "2026-03-08");
      await control("input[type=date]", "结束日期", "2026-03-08");
      await hit("应用筛选");
      await see("共 1 个事件");
      await see("全天活动");
      assert.equal(await app.evaluate(`${scope}.innerText.includes("纽约时区")`), false);
      await control("input[type=date]", "起始日期", "2026-03-09");
      await control("input[type=date]", "结束日期", "2026-03-09");
      await hit("应用筛选");
      await see("没有符合条件的事件");
      await hit("清除筛选");
      await see("共 10 个事件");
      await app.evaluate(`${scope}.querySelector("h3").scrollIntoView({ block: "start", behavior: "instant" })`);
      await delay(150);
      const shot = await app.cdp("Page.captureScreenshot", { format: "png" });
      await writeFile(path.join(auditDir, "windows-calendar-" + key + ".png"), Buffer.from(shot.data, "base64"));

      const single = key + "-single.ics";
      const batch = key + "-batch.ics";
      await hit("导出 ICS… 纽约时区");
      await app.saveNative("cancel", single);
      await see("已取消导出");
      assert.equal((await readdir(output)).includes(single), false);
      await hit("导出 ICS… 纽约时区");
      await app.saveNative("choose", single);
      await see("已保存 1 个事件至 " + single);
      for (const event of ["普通会议", "全天活动", "纽约时区", "每周会议", "全天重复"]) {
        await app.checkRow(event, scope);
      }
      await see("已选择 5 项");
      await hit("导出所选事件…");
      await app.saveNative("choose", batch);
      await see("已保存 5 个事件至 " + batch);
      const singlePath = path.join(output, single);
      const batchPath = path.join(output, batch);
      const batchHash = await streamSha256(batchPath);
      await hit("导出所选事件…");
      await app.saveNative("choose", batch);
      await see("同名文件已存在");
      assert.equal(await streamSha256(batchPath), batchHash);
      const verifier = path.join(import.meta.dirname, "../src-tauri/fixtures/calendar/verify-ics.py");
      const { stdout } = await execFileAsync("python", ["-B", verifier, singlePath, batchPath], { windowsHide: true });
      result.checks.push({ mode: key, ...JSON.parse(stdout), noOverwrite: true, cancelPreservedDestination: true, batchSha256: batchHash });
      await copyFile(singlePath, path.join(auditDir, single));
      await copyFile(batchPath, path.join(auditDir, batch));
      if (encrypted) {
        await app.clickButton("锁定并关闭", encryptedPanel);
        await app.waitText("备份已关闭，当前会话已清除");
        assert.equal(await app.evaluate(`Boolean(${scope})`), false);
      } else {
        await app.clickButton("备份日历");
      }
    }

    await open(names[2], false);
    await app.clickButton("备份日历");
    await see("这份备份没有日历数据库");
    await app.clickButton("备份日历");
    await open(names[3], true);
    await unlock();
    await see("日历格式或数据库附属文件暂不支持");
    assert.deepEqual(await Promise.all(sources.map(snapshotTree)), before);
    result.missingDatabase = true;
    result.sidecarRejected = true;
    result.sourceHashesUnchanged = true;
    await writeFile(path.join(auditDir, "calendar-desktop-results.json"), JSON.stringify(result, null, 2) + "\n");
    console.log(JSON.stringify(result, null, 2));
  } finally {
    await app.gracefulClose();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });

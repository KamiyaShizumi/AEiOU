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
const auditDir = path.join(projectRoot, "build", "audit", "AEiOU-voice-memos");
const closingDir = path.join(projectRoot, "build", "audit", "AEiOU-backup-library", "closing-audit");
const metadata = JSON.parse(await readFile(path.join(auditDir, "AEiOU-Unpack-x64", "build.json"), "utf8"));
const baselineExe = path.join(auditDir, "AEiOU-Unpack-x64", "AEiOU.exe");
const pickerScript = path.join(closingDir, "operate-picker.ps1");
const fixtureGen = path.join(import.meta.dirname, "../src-tauri/fixtures/voice-memos/generate.py");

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
            item => (item.getAttribute('aria-label') ?? item.textContent.trim()) === ${JSON.stringify(ariaLabel)}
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
  const scratch = await mkdtemp(path.join(projectRoot, ".work", "workflow-expansion", "vm-"));
  await copyFile(baselineExe, path.join(scratch, "AEiOU.exe"));
  const data = path.join(scratch, "workflow-audit");
  const backupRoot = path.join(data, "synthetic-backup-folders");
  const output = path.join(data, "synthetic-exports");
  const app = await launchIsolatedCandidate(scratch);
  const scope = `document.querySelector('section[aria-label="语音备忘录"]')`;
  const see = value => until(() => app.evaluate(
    `Boolean(${scope}?.innerText.includes(${JSON.stringify(value)}))`), "Missing voice memo feedback: " + value);
  const hit = label => app.clickButton(label, scope);
  const show = label => app.clickButton(label);
  const makeFolder = name => mkdir(path.join(output, name), { recursive: true });
  const first = "Media/Recordings/Synthetic Tone.m4a";
  const second = "Library/Recordings/Synthetic Tone.m4a";
  const large = "Library/Application Support/com.apple.voicememos/Recordings/Large.m4a";
  const missing = "Media/Recordings/Missing.m4a";
  const damaged = "Media/Recordings/Damaged.m4a";
  const result = { version: metadata.version, sha256: metadata.sha256, checks: [] };
  try {
    await execFileAsync("python", ["-B", fixtureGen, backupRoot], { windowsHide: true, timeout: 60_000 });
    const expected = JSON.parse(await readFile(path.join(data, "voice-expected.json"), "utf8"));
    const sources = ["A-Voice-Plain", "A-Voice-Encrypted", "A-Voice-Empty"].map(name => path.join(backupRoot, name));
    const before = await Promise.all(sources.map(snapshotTree));
    for (const encrypted of [false, true]) {
      const key = encrypted ? "encrypted" : "plain";
      await show(encrypted ? "打开加密备份…" : "打开备份文件夹…");
      await app.chooseNative("choose", encrypted ? "A-Voice-Encrypted" : "A-Voice-Plain");
      if (encrypted) {
        await app.setControl("input[type=password]", "原备份密码", "synthetic-incorrect");
        await show("解锁备份");
        await app.waitText("密码不正确");
        await app.setControl("input[type=password]", "原备份密码", PASSWORD);
        await show("解锁备份");
      }
      const panel = encrypted ? `document.querySelector('section[aria-label="加密备份"]')` : `document`;
      await app.clickButton("语音备忘录", panel);
      await see("共 5 项");
      assert.equal(await app.evaluate(`${scope}.querySelectorAll("tbody tr").length`), 5);
      assert.equal(await app.evaluate(`${scope}.innerText.includes('Layer.m4a') || ${scope}.innerText.includes('Unrelated.m4a')`), false);
      await app.setControl("input[type=search]", "搜索录音文件名", "Synthetic Tone", scope);
      await see("共 2 项");
      await app.setControl("input[type=search]", "搜索录音文件名", "", scope);
      await see("共 5 项");

      await hit("试听 " + first);
      const audio = `${scope}?.querySelector("audio")`;
      await until(() => app.evaluate(`(${audio}?.readyState ?? 0) >= 2`), "The WebView2 audio element could not decode the synthetic recording.");
      const playback = await app.cdp("Runtime.evaluate", {
        expression: `(async () => {
          const audio = ${audio};
          const context = new AudioContext();
          const source = context.createMediaElementSource(audio);
          const meter = context.createAnalyser();
          source.connect(meter);
          meter.connect(context.destination);
          await context.resume();
          await audio.play();
          const samples = new Float32Array(meter.fftSize);
          let rms = 0;
          for (let attempt = 0; attempt < 12 && audio.currentTime < 0.5; attempt++) {
            await new Promise(resolve => setTimeout(resolve, 65));
            meter.getFloatTimeDomainData(samples);
            rms = Math.max(rms, Math.sqrt(samples.reduce((sum, value) => sum + value ** 2, 0) / samples.length));
          }
          audio.pause();
          const evidence = { seconds: audio.currentTime, duration: audio.duration, rms };
          await context.close();
          return evidence;
        })()`, userGesture: true, awaitPromise: true, returnByValue: true,
      });
      if (playback.exceptionDetails) throw new Error(playback.exceptionDetails.exception?.description ?? playback.exceptionDetails.text);
      const signal = playback.result.value;
      assert.ok(signal.seconds >= 0.3 && signal.duration > 3 && signal.rms > 0.01, JSON.stringify(signal));
      await app.evaluate(`(() => {
        const player = ${audio};
        player.currentTime = 1.2;
        player.scrollIntoView({ block: "center", behavior: "instant" });
      })()`);
      await delay(180);
      const shot = await app.cdp("Page.captureScreenshot", { format: "png" });
      await writeFile(path.join(auditDir, "windows-voice-" + key + ".png"), Buffer.from(shot.data, "base64"));

      await hit("试听 " + missing);
      await see("备份中缺少此录音原件");
      await hit("试听 " + damaged);
      await see("无法播放此录音");
      await hit("试听 " + large);
      await see("录音超过 16 MiB");
      await hit("关闭预览");
      assert.equal(await app.evaluate(`Boolean(${audio})`), false);

      await makeFolder(key + "-single");
      await hit("导出原件… " + first);
      await app.chooseNative("choose", key + "-single");
      await see("已保存 1 / 跳过已有项 0");
      const only = Object.fromEntries(await snapshotTree(path.join(output, key + "-single")));
      assert.deepEqual(only, { [path.join("MediaDomain", first)]: expected["MediaDomain/" + first] });

      for (const item of [first, second, large, missing, damaged]) await app.checkRow(item, scope);
      await hit("预检导出");
      await see("已勾选共有 5 项");
      await makeFolder(key + "-batch");
      await hit("选择目录并导出…");
      await app.chooseNative("choose", key + "-batch");
      await see("已保存 3 / 跳过已有项 0 / 缺失 1 / 损坏 1");
      const target = path.join(output, key + "-batch");
      const outputs = Object.fromEntries((await snapshotTree(target)).map(([file, digest]) => [file.replaceAll("\\", "/"), digest]));
      assert.deepEqual(outputs, expected);
      await hit("选择目录并导出…");
      await app.chooseNative("choose", key + "-batch");
      await see("已保存 0 / 跳过已有项 3 / 缺失 1 / 损坏 1");
      assert.deepEqual(Object.fromEntries((await snapshotTree(target)).map(([file, digest]) => [file.replaceAll("\\", "/"), digest])), outputs);
      result.checks.push({ mode: key, entries: 5, filenameSearchMatches: 2, playback: signal, originalsSaved: 3, alreadyExisting: 3, missing: 1,
        corrupt: 1, outputSha256: outputs });
      if (encrypted) {
        await hit("试听 " + first);
        await until(() => app.evaluate(`Boolean(${audio})`), "Expected mounted player before lock");
        await app.clickButton("锁定并关闭", panel);
        await app.waitText("备份已关闭，当前会话已清除");
        assert.equal(await app.evaluate(`Boolean(${audio})`), false);
        assert.equal(await app.evaluate(`Boolean(${scope})`), false);
        result.playerRemovedOnLock = true;
      } else {
        await app.clickButton("语音备忘录");
      }
    }
    await show("打开备份文件夹…");
    await app.chooseNative("choose", "A-Voice-Empty");
    await app.clickButton("语音备忘录");
    await see("清单里没有可列出的录音");
    assert.equal(await app.evaluate(`Boolean(${scope}?.querySelector("tbody tr"))`), false);
    assert.deepEqual(await Promise.all(sources.map(snapshotTree)), before);
    result.emptyManifest = true;
    result.sourceHashesUnchanged = true;
    await writeFile(path.join(auditDir, "voice-desktop-results.json"), JSON.stringify(result, null, 2) + "\n");
    console.log(JSON.stringify(result, null, 2));
  } finally { await app.gracefulClose(); }
}

main().catch(error => { console.error(error); process.exitCode = 1; });

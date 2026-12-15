// SPDX-License-Identifier: GPL-3.0-or-later

import assert from "node:assert/strict";
import { test } from "node:test";
import { createMockBackend } from "../shared/frontend/mock.ts";

const tablet = "sim-tablet";
const phone = "sim-phone";

function setup(t, scenario = "ready") {
  const session = createMockBackend({ scenario, stepIntervalMs: null });
  t.after(session.dispose);
  return session;
}

test("empty, trust, multiple-device and disconnected scenarios expose distinct states", t => {
  const empty = setup(t, "empty").backend.getSnapshot();
  assert.equal(empty.contractVersion, "0.5.0");
  assert.equal(empty.source, "simulated");
  assert.deepEqual(empty.devices, []);
  const untrusted = setup(t, "trust_required").backend.getSnapshot().devices[0];
  assert.equal(untrusted.trust, "trust_required");
  assert.deepEqual(untrusted.backupModes, []);
  assert.equal(setup(t).backend.getSnapshot().devices.length, 2);
  const lastSeen = setup(t, "disconnected").backend.getSnapshot().devices[0];
  assert.equal(lastSeen.connection, "disconnected");
  assert.equal(lastSeen.measurements[0].status, "stale");
});

test("measurements preserve zero, unavailable readings and the PD limit separately", t => {
  const { devices } = setup(t).backend.getSnapshot();
  const byKind = Object.fromEntries(devices[0].measurements.map(item => [item.kind, item]));
  assert.equal(byKind.battery_net_power_w.value, 0);
  assert.equal(byKind.battery_net_power_w.status, "available");
  assert.equal(byKind.usb_pd_negotiated_limit_w.value, 9);
  assert.equal(byKind.usb_device_input_power_w.value, null);
  assert.equal(byKind.usb_port_output_power_w.status, "unavailable");
});

test("subscriptions return cached snapshots and unsubscribe from later changes", async t => {
  const { backend, advance } = setup(t);
  const list = [];
  const initial = backend.getSnapshot();
  assert.equal(initial, backend.getSnapshot());
  const unsubscribe = backend.subscribe(() => list.push(backend.getSnapshot()));
  const start = await backend.startBackup({ deviceId: tablet, mode: "full" });
  assert.equal(start.ok, true);
  assert.equal(list.length, 1);
  assert.equal(list[0], backend.getSnapshot());
  assert.notEqual(initial, list[0]);
  assert.deepEqual(initial.backups, []);
  unsubscribe();
  advance();
  assert.equal(list.length, 1);
});

test("full backup completes after verification and serializes same-device requests", async t => {
  const { backend, advance } = setup(t);
  assert.equal((await backend.startBackup({ deviceId: phone, mode: "full" })).error, "trust_required");
  assert.equal((await backend.startBackup({ deviceId: "missing", mode: "full" })).error, "device_not_found");
  const [first, duplicate] = await Promise.all([
    backend.startBackup({ deviceId: tablet, mode: "full" }),
    backend.startBackup({ deviceId: tablet, mode: "full" }),
  ]);
  assert.equal(first.ok, true);
  assert.equal(duplicate.error, "task_in_progress");
  const states = [];
  for (let index = 0; index < 5; index++) {
    advance();
    states.push(backend.getSnapshot().backups[0].state);
    if (states.at(-1) === "committing") {
      assert.equal((await backend.cancelBackup(first.value.id)).error, "task_not_cancellable");
    }
  }
  assert.deepEqual(states, ["transferring", "transferring", "committing", "verifying", "completed"]);
  const completed = backend.getSnapshot().backups[0];
  assert.equal(completed.bytesTransferred, completed.totalBytes);
  assert.equal(completed.bytesPerSecond, null);
});

test("incremental backup exposes unknown totals and remains cancelled after more ticks", async t => {
  const { backend, advance } = setup(t);
  const started = await backend.startBackup({ deviceId: tablet, mode: "incremental" });
  assert.equal(started.value.totalBytes, null);
  advance();
  const cancelled = await backend.cancelBackup(started.value.id);
  assert.equal(cancelled.value.state, "cancelled");
  assert.equal(cancelled.value.canCancel, false);
  advance();
  assert.equal(backend.getSnapshot().backups[0], cancelled.value);
});

test("disconnect fails ongoing work, marks readings stale and allows a fresh task after reconnect", async t => {
  const { backend, advance, setDeviceConnected } = setup(t);
  await backend.startBackup({ deviceId: tablet, mode: "full" });
  advance();
  setDeviceConnected(tablet, false);
  const snapshot = backend.getSnapshot();
  assert.equal(snapshot.backups[0].state, "failed");
  assert.equal(snapshot.backups[0].error, "device_disconnected");
  assert.equal(snapshot.devices[0].measurements[1].status, "stale");
  assert.equal(snapshot.devices[0].measurements[1].value, 0);
  assert.equal((await backend.startBackup({ deviceId: tablet, mode: "full" })).error, "device_disconnected");
  setDeviceConnected(tablet, true);
  assert.equal(backend.getSnapshot().devices[0].measurements[1].status, "available");
  assert.equal((await backend.startBackup({ deviceId: tablet, mode: "full" })).ok, true);
  assert.equal(backend.getSnapshot().backups[0].state, "failed");
});

test("automatic playback finishes without manual stepping", { timeout: 5000 }, async t => {
  const { backend, dispose } = createMockBackend({ stepIntervalMs: 1 });
  t.after(dispose);
  const finished = new Promise(resolve => {
    const unsubscribe = backend.subscribe(() => {
      if (backend.getSnapshot().backups[0].state === "completed") {
        unsubscribe();
        resolve();
      }
    });
  });
  assert.equal((await backend.startBackup({ deviceId: tablet, mode: "full" })).ok, true);
  await finished;
  dispose();
  assert.equal((await backend.startBackup({ deviceId: tablet, mode: "full" })).error, "backend_unavailable");
});

test("readDeviceDetails returns simulated details and enforces trust and connection", async t => {
  const { backend, setDeviceConnected } = setup(t);
  const trusted = await backend.readDeviceDetails(tablet);
  assert.equal(trusted.ok, true);
  assert.equal(trusted.value.storage?.totalDiskBytes, 128_000_000_000);
  assert.equal(trusted.value.storage?.source, "Simulated");
  assert.equal((await backend.readDeviceDetails(phone)).error, "trust_required");
  assert.equal((await backend.readDeviceDetails("missing")).error, "device_not_found");
  setDeviceConnected(tablet, false);
  assert.equal((await backend.readDeviceDetails(tablet)).error, "device_disconnected");
});

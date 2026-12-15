// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import type { DesktopConnection } from "../backend/desktop.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import { HomeScreenLayout } from "./HomeScreenLayout.tsx";

type AppRow = { readonly bundleId: string; readonly name: string | null; readonly version: string | null };
type Request =
  | { phase: "idle" | "loading" }
  | { phase: "failed"; error: unknown }
  | { phase: "ready"; apps: readonly AppRow[] };

export function InstalledAppsPage({ device, connection, synthetic }: {
  readonly device?: DeviceSnapshot;
  readonly connection: DesktopConnection;
  readonly synthetic: boolean;
}) {
  const { t, locale } = useI18n();
  const workflows = workflowCopy(locale);
  const labels = workflows.apps;
  const reasons = t.backups.disabledReasons;
  const [request, setRequest] = useState<Request>({ phase: "idle" });
  const [query, setQuery] = useState("");

  const blocked = connection !== "ready" ? t.desktop.connection[connection]
    : !device ? reasons.noDevice
    : device.connection === "disconnected" ? reasons.disconnected
    : device.trust === "trust_required" ? reasons.trustRequired
    : device.trust === "locked" ? reasons.locked
    : device.trust !== "trusted" ? reasons.unknownTrust
    : undefined;

  async function load() {
    if (!device || blocked || request.phase === "loading") return;
    setRequest({ phase: "loading" });
    try {
      const apps = await invoke<readonly AppRow[]>("list_device_apps", { deviceId: device.id });
      setRequest({ phase: "ready", apps });
    } catch (error) {
      setRequest({ phase: "failed", error });
    }
  }

  let status = blocked;
  if (!status && request.phase === "loading") status = labels.loading;
  if (!status && request.phase === "failed") {
    status = request.error === "device_disconnected" || request.error === "device_not_found" ? reasons.disconnected
      : request.error === "device_locked" ? reasons.locked
      : request.error === "trust_required" ? reasons.trustRequired
      : request.error === "task_in_progress" ? t.backups.errors.task_in_progress
      : request.error === "operation_unavailable" ? labels.unavailable
      : labels.failed;
  }
  const apps = !blocked && request.phase === "ready" ? request.apps : undefined;
  const search = query.trim().toLocaleLowerCase(locale);
  const rows = apps?.filter(app => app.name?.toLocaleLowerCase(locale).includes(search)
    || app.bundleId.toLowerCase().includes(search))
    .sort((a, b) => (a.name ?? a.bundleId).localeCompare(b.name ?? b.bundleId, locale));

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{labels.title}</h1>
        {synthetic && <p className="page-sub">{workflows.synthetic}</p>}
      </header>
      <HomeScreenLayout deviceId={device?.id} blocked={blocked} />
      <section className="section-block" aria-label={labels.title}>
        <div className="filter-row">
          <Button variant="quiet" disabled={Boolean(blocked) || request.phase === "loading"} onClick={() => void load()}>
            {labels.action}
          </Button>
          {Boolean(apps?.length) && (
            <input type="search" className="input" aria-label={labels.search} placeholder={labels.search}
              value={query} onChange={event => setQuery(event.currentTarget.value)} />
          )}
        </div>
        <p className="page-sub" role="status">
          {status ?? (apps && rows && (apps.length === 0 ? labels.empty
            : rows.length === 0 ? labels.noMatches : labels.count(rows.length, apps.length)))}
        </p>
        {Boolean(rows?.length) && (
          <table className="data-table" aria-label={labels.title}>
            <thead><tr><th scope="col">{labels.name}</th><th scope="col">{labels.version}</th>
              <th scope="col">{labels.bundleId}</th></tr></thead>
            <tbody>{rows?.map(app => (
              <tr key={app.bundleId}>
                <td style={{ overflowWrap: "anywhere" }}>{app.name ?? "—"}</td>
                <td style={{ overflowWrap: "anywhere" }}>{app.version ?? "—"}</td>
                <td style={{ overflowWrap: "anywhere" }}>{app.bundleId}</td>
              </tr>
            ))}</tbody>
          </table>
        )}
      </section>
    </div>
  );
}

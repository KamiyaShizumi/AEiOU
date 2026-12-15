// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import styles from "./HomeScreenLayout.module.css";

type App = { readonly bundleId: string; readonly name: string | null; readonly version: string | null };

type Icon =
  | { readonly kind: "empty" }
  | { readonly kind: "app"; readonly bundleId: string; readonly name: string | null }
  | { readonly kind: "folder"; readonly name: string | null; readonly pages: readonly (readonly Icon[])[] }
  | { readonly kind: "unknown"; readonly name: string | null; readonly displayIdentifier: string | null };

type Layout = {
  readonly dock: readonly Icon[];
  readonly pages: readonly (readonly Icon[])[];
  readonly apps: readonly App[] | null;
};

type ReadState =
  | { phase: "idle" | "loading" }
  | { phase: "failed"; error: unknown }
  | { phase: "ready"; layout: Layout };

export function HomeScreenLayout({ deviceId, blocked }: { readonly deviceId?: string; readonly blocked?: string }) {
  const { t, locale } = useI18n();
  const labels = workflowCopy(locale).homeScreen;
  const reasons = t.backups.disabledReasons;
  const [request, setRequest] = useState<ReadState>({ phase: "idle" });

  async function load() {
    if (!deviceId || blocked || request.phase === "loading") return;
    setRequest({ phase: "loading" });
    try {
      const layout = await invoke<Layout>("read_home_screen_layout", { deviceId });
      setRequest({ phase: "ready", layout });
    } catch (error) {
      setRequest({ phase: "failed", error });
    }
  }

  const layout = !blocked && request.phase === "ready" ? request.layout : undefined;
  const apps = new Map(layout?.apps?.map(app => [app.bundleId.toLowerCase(), app]));
  let status = blocked;
  if (!status && request.phase === "loading") status = labels.loading;
  if (!status && request.phase === "failed") {
    status = request.error === "device_disconnected" || request.error === "device_not_found" ? reasons.disconnected
      : request.error === "trust_required" ? reasons.trustRequired
      : request.error === "device_locked" ? reasons.locked
      : request.error === "task_in_progress" ? t.backups.errors.task_in_progress
      : request.error === "layout_prohibited" ? labels.prohibited
      : request.error === "layout_unsupported" ? labels.unsupported
      : request.error === "layout_invalid" ? labels.invalid
      : labels.failed;
  }
  if (layout) status = labels.loaded(layout.pages.length);

  return (
    <section className="section-block" aria-labelledby="home-screen-title">
      <h2 id="home-screen-title">{labels.title}</h2>
      <div className="filter-row">
        <Button variant="quiet" disabled={Boolean(blocked) || request.phase === "loading"} onClick={() => void load()}>
          {labels.action}
        </Button>
      </div>
      <p className="page-sub" role="status">{status}</p>
      {layout && (
        <div className={styles.layout}>
          <p className="page-sub">{labels.orderHint}</p>
          {layout.apps === null && <p className="page-sub">{labels.metadataUnavailable}</p>}
          <details className={styles.group} open>
            <summary>{labels.dock}</summary>
            <IconList rows={layout.dock} apps={apps} />
          </details>
          {layout.pages.map((page, index) => (
            <details key={index} className={styles.group}>
              <summary>{labels.page(index + 1)}</summary>
              <IconList rows={page} apps={apps} />
            </details>
          ))}
        </div>
      )}
    </section>
  );
}

function IconList({ rows, apps }: {
  readonly rows: readonly Icon[];
  readonly apps: ReadonlyMap<string, App>;
}) {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).homeScreen;
  if (!rows.length) return <p className="page-sub">{labels.emptyPage}</p>;

  return (
    <ol className={styles.icons}>
      {rows.map((icon, index) => (
        <li key={index}><IconRow icon={icon} apps={apps} /></li>
      ))}
    </ol>
  );
}

function IconRow({ icon, apps }: { readonly icon: Icon; readonly apps: ReadonlyMap<string, App> }) {
  const { locale } = useI18n();
  const { homeScreen: labels, apps: appLabels } = workflowCopy(locale);
  switch (icon.kind) {
    case "empty":
      return <span className="page-sub">{labels.emptySlot}</span>;
    case "folder":
      return (
        <details className={styles.folder}>
          <summary>{labels.folder(icon.name, icon.pages.length)}</summary>
          {icon.pages.length === 0 && <p className="page-sub">{labels.emptyFolder}</p>}
          {icon.pages.map((page, index) => (
            <details key={index} className={styles.group}>
              <summary>{labels.folderPage(index + 1)}</summary>
              <IconList rows={page} apps={apps} />
            </details>
          ))}
        </details>
      );
    case "unknown":
    case "app": {
      const id = icon.kind === "app" ? icon.bundleId : icon.displayIdentifier;
      const app = id ? apps.get(id.toLowerCase()) : undefined;
      const title = app?.name ?? icon.name ?? (icon.kind === "app" ? icon.bundleId : labels.unknownIcon);
      const bundleId = app?.bundleId ?? (icon.kind === "app" ? icon.bundleId : null);
      return (
        <div>
          <span>{title}</span>
          {bundleId && (
            <dl className={styles.fields}>
              <dt>{appLabels.bundleId}</dt><dd>{bundleId}</dd>
              <dt>{appLabels.version}</dt><dd>{app?.version ?? labels.unknownVersion}</dd>
            </dl>
          )}
          {icon.kind === "unknown" && title !== labels.unknownIcon && <p className="page-sub">{labels.unknownIcon}</p>}
          {icon.kind === "unknown" && id && (
            <dl className={styles.fields}>
              <dt>{labels.iconIdentifier}</dt><dd>{id}</dd>
            </dl>
          )}
        </div>
      );
    }
  }
}

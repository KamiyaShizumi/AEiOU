// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import type { DesktopState } from "../backend/desktop.ts";
import { writeClipboard, formatBytes } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import { FactList } from "../ui/FactList.tsx";
import { LocalDirectoryBrowser, LocalHeicConverter } from "./LocalTools.tsx";

export function ConnectionPage({ desktop, device, count, onRefresh, refreshing }: {
  readonly desktop: DesktopState;
  readonly device?: DeviceSnapshot;
  readonly count: number;
  readonly onRefresh?: () => void;
  readonly refreshing?: boolean;
}) {
  const { locale, t } = useI18n();
  const labels = workflowCopy(locale);
  const [feedback, setFeedback] = useState<string>();
  const service = desktop.phase === "ready" ? desktop.info.appleService
    : desktop.phase === "loading" ? "checking" : "unavailable";
  const scanning = desktop.phase === "ready" ? desktop.connection : service;
  const discovery = service !== "running" ? (service === "checking" ? "checking" : "unavailable")
    : scanning === "ready" ? (count ? "detected" : "none")
    : scanning === "unavailable" ? "scan_error" : scanning === "checking" ? "checking" : "unavailable";
  const selected = !device ? "no_selection" : device.connection === "disconnected" ? "disconnected"
    : device.connectionIssue === "invalid_response" ? "invalid_response" : device.trust;
  const hint = service !== "running" ? (service === "checking" ? undefined : labels.hints[service])
    : discovery === "scan_error" || discovery === "none" ? labels.hints[discovery]
    : selected === "no_selection" || selected === "trusted" ? undefined : labels.hints[selected];

  async function copy() {
    // Use a whitelist of states. The device object never enters the report.
    const ok = await writeClipboard(JSON.stringify({
      product: "AEiOU",
      kind: "connection",
      schemaVersion: 1,
      appVersion: __AEIOU_BUILD_INFO__.version,
      service, discovery, connectedCount: count, selectedState: selected,
    }, null, 2));
    setFeedback(ok ? labels.copied : t.app.copyFailed);
  }

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{labels.connection}</h1>
        {desktop.phase === "ready" && desktop.info.workflowAudit && <p className="page-sub">{labels.synthetic}</p>}
      </header>
      <section className="section-block" aria-label={labels.connection}>
        <FactList rows={[
          { key: "service", label: labels.service, value: labels.states[service] },
          { key: "discovery", label: labels.discovery, value: labels.states[discovery] },
          { key: "selected", label: labels.selected, value: labels.states[selected] },
        ]} />
        {hint && <p role="status" className="page-sub">{hint}</p>}
        <div className="filter-row">
          {onRefresh && <Button variant="quiet" disabled={refreshing} onClick={() => { setFeedback(undefined); onRefresh(); }}>
            {labels.refresh}
          </Button>}
          <Button variant="quiet" onClick={() => void copy()}>{labels.copy}</Button>
        </div>
        {feedback && <p role="status" className="page-sub">{feedback}</p>}
      </section>
    </div>
  );
}

type DuplicateFolder = { readonly id: string; readonly name: string };

interface DuplicateScan {
  readonly checked: number;
  readonly limited: boolean;
  readonly groups: readonly { readonly bytes: number; readonly paths: readonly { root: number; path: string }[] }[];
}

export function ToolboxPage() {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).duplicates;
  const [busy, setBusy] = useState<"picking" | "scanning">();
  const [folders, setFolders] = useState<readonly DuplicateFolder[]>([]);
  const [result, setResult] = useState<DuplicateScan>();
  const [feedback, setFeedback] = useState<string>();

  function scanError(reason: unknown) {
    return reason === "busy" ? labels.busy : reason === "folder_limit" ? labels.maximum : labels.failed;
  }

  async function choose() {
    setBusy("picking");
    setFeedback(undefined);
    try {
      const selection = await invoke<{ folders: readonly DuplicateFolder[]; added: boolean } | null>(
        "choose_duplicate_folder", { activeIds: folders.map(folder => folder.id), simplifiedChinese: locale === "zh-CN" },
      );
      if (selection?.added) {
        setFolders(selection.folders);
        setResult(undefined);
      } else if (selection) {
        setFeedback(labels.already);
      }
    } catch (reason) {
      setFeedback(scanError(reason));
    } finally {
      setBusy(undefined);
    }
  }

  async function scan() {
    setBusy("scanning");
    setFeedback(undefined);
    setResult(undefined);
    try {
      setResult(await invoke<DuplicateScan>("find_duplicates", { folderIds: folders.map(folder => folder.id) }));
    } catch (reason) {
      setFeedback(scanError(reason));
    } finally {
      setBusy(undefined);
    }
  }

  function folderLabel(root: number) {
    const folder = folders[root];
    if (!folder) return "";
    return folders.some(candidate => candidate.id !== folder.id && candidate.name === folder.name) ?
      `${folder.name} (${root + 1})` : folder.name;
  }

  return (
    <div>
      <header className="page-header"><h1 className="page-title">{workflowCopy(locale).tools}</h1></header>
      <LocalDirectoryBrowser />
      <LocalHeicConverter />
      <section className="section-block" aria-label={labels.title}>
        <h2 className="section-heading">{labels.title}</h2>
        <p className="page-sub">{labels.help}</p>
        <div className="filter-row">
          <Button disabled={Boolean(busy)} onClick={() => void choose()}>{labels.choose}</Button>
          <Button variant="primary" disabled={Boolean(busy) || folders.length === 0} onClick={() => void scan()}>
            {labels.start}
          </Button>
          {folders.length > 0 && <Button variant="ghost" disabled={Boolean(busy)} onClick={() => {
            setFolders([]); setResult(undefined); setFeedback(undefined);
          }}>{labels.clear}</Button>}
        </div>
        {folders.length > 0 && (
          <ul aria-label={labels.folders}>{folders.map((folder, index) => (
            <li key={folder.id} style={{ overflowWrap: "anywhere" }}>{folderLabel(index)}</li>
          ))}</ul>
        )}
        <p role="status" className="page-sub">{busy === "picking" ? labels.picking : busy === "scanning" ? labels.scanning :
          feedback ?? (result ? result.groups.length ? labels.groups(result.groups.length) : labels.empty : undefined)}</p>
        {result && (
          <>
            <p className="page-sub">{labels.count(result.checked)}</p>
            {result.limited && <p className="page-sub">{labels.limited}</p>}
            {result.groups.map(({ bytes, paths }, index) => (
              <div key={index} className="section-block">
                <h3 className="section-heading">{formatBytes(bytes)}</h3>
                <ul>{paths.map(({ root, path }) => (
                  <li key={JSON.stringify([root, path])} style={{ overflowWrap: "anywhere" }}>
                    {folderLabel(root)} / {path}
                  </li>
                ))}</ul>
              </div>
            ))}
          </>
        )}
      </section>
    </div>
  );
}

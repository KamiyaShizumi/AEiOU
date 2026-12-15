// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { formatBytes } from "../backend/format.ts";
import type { DesktopConnection } from "../backend/desktop.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface FolderListing {
  scanId: string;
  entries: { name: string; directory: boolean; bytes: number | null }[];
  skipped: boolean;
  limited: boolean;
}

interface SavedFile { name: string; bytes: number; sha256: string }

const MAX_SAVE_BYTES = 16 * 1024 ** 3;

export function DeviceFilesPage({ device, connection, synthetic }: {
  readonly device?: DeviceSnapshot;
  readonly connection: DesktopConnection;
  readonly synthetic: boolean;
}) {
  const { t, locale } = useI18n();
  const workflows = workflowCopy(locale);
  const labels = workflows.deviceFiles;
  const table = workflows.directory;
  const reasons = t.backups.disabledReasons;
  const [current, setCurrent] = useState<{ segments: string[]; listing: FolderListing }>();
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<string>();
  const [saving, setSaving] = useState<string>();
  const [cancelling, setCancelling] = useState(false);
  const savingId = useRef<string | undefined>(undefined);
  const blocked = connection !== "ready" ? t.desktop.connection[connection]
    : !device ? reasons.noDevice
    : device.connection === "disconnected" ? reasons.disconnected
    : device.trust === "trust_required" ? reasons.trustRequired
    : device.trust === "locked" ? reasons.locked
    : device.trust !== "trusted" ? reasons.unknownTrust : undefined;

  useEffect(() => () => {
    const id = savingId.current;
    savingId.current = undefined;
    if (id) void invoke("cancel_device_file_save", { id }).catch(() => {});
  }, []);

  async function save(entryIndex: number) {
    if (!device || blocked || busy || !current || savingId.current) return;
    const id = crypto.randomUUID();
    savingId.current = id;
    setSaving(current.listing.entries[entryIndex].name);
    setFeedback(undefined);
    try {
      const result = await invoke<SavedFile | null>("save_device_file", {
        deviceId: device.id, scanId: current.listing.scanId, entryIndex, id, simplifiedChinese: locale === "zh-CN",
      });
      if (savingId.current === id) setFeedback(result ? labels.saved(result.name) : labels.cancelled);
    } catch (error) {
      if (savingId.current !== id) return;
      const messages: Record<string, string> = {
        cancelled: labels.cancelled,
        exists: labels.exists,
        invalid_selection: labels.changed,
        source_changed: labels.changed,
        invalid_destination: labels.invalidDestination,
        device_disconnected: reasons.disconnected,
        device_locked: reasons.locked,
        trust_required: reasons.trustRequired,
        task_in_progress: t.backups.errors.task_in_progress,
        picker_unavailable: labels.pickerFailed,
      };
      setFeedback(typeof error === "string" ? messages[error] ?? labels.saveFailed : labels.saveFailed);
    } finally {
      if (savingId.current === id) {
        savingId.current = undefined;
        setSaving(undefined);
        setCancelling(false);
      }
    }
  }

  async function cancelSave() {
    const id = savingId.current;
    if (!id || cancelling) return;
    setCancelling(true);
    try {
      await invoke("cancel_device_file_save", { id });
    } catch {
      if (savingId.current === id) setCancelling(false);
    }
  }

  async function read(segments: string[]) {
    if (!device || blocked || busy || savingId.current) return;
    setBusy(true);
    setFeedback(undefined);
    try {
      const listing = await invoke<FolderListing>("list_device_files", { deviceId: device.id, segments });
      setCurrent({ segments, listing });
    } catch (error) {
      setFeedback(error === "trust_required" ? reasons.trustRequired
        : error === "device_locked" ? reasons.locked
        : error === "device_not_found" || error === "device_disconnected" ? reasons.disconnected
        : error === "task_in_progress" ? t.backups.errors.task_in_progress
        : labels.failed);
      if (error === "device_not_found" || error === "device_disconnected" || error === "trust_required"
        || error === "device_locked") setCurrent(undefined);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{labels.title}</h1>
        {synthetic && <p className="page-sub">{workflows.synthetic}</p>}
      </header>
      <section className="section-block" aria-label={labels.title}>
        <div className="filter-row">
          <Button disabled={busy || Boolean(saving) || Boolean(blocked)} onClick={() => void read(current?.segments ?? [])}>{labels.read}</Button>
          {current && current.segments.length > 0 && (
            <Button disabled={busy || Boolean(saving) || Boolean(blocked)} onClick={() => void read(current.segments.slice(0, -1))}>{table.up}</Button>
          )}
          {saving && <Button disabled={cancelling} onClick={() => void cancelSave()}>{labels.cancelSave}</Button>}
        </div>
        <p className="page-sub" role="status">{blocked ?? (busy ? labels.loading
          : saving ? (cancelling ? labels.cancelling : labels.saving(saving)) : feedback)}</p>
        {!blocked && current && (
          <>
            <p className="page-sub" style={{ overflowWrap: "anywhere" }}>{[labels.root, ...current.segments].join(" / ")}</p>
            {current.listing.limited && <p className="page-sub">{labels.limited}</p>}
            {current.listing.skipped && <p className="page-sub">{labels.skipped}</p>}
            {current.segments.length === 8 && <p className="page-sub">{labels.depth}</p>}
            {current.listing.entries.length === 0 ? <p className="page-sub">{labels.empty}</p> : (
              <table className="data-table" aria-label={labels.title}>
                <thead><tr><th scope="col">{table.name}</th><th scope="col">{table.kind}</th><th scope="col">{table.size}</th><th scope="col">{labels.actions}</th></tr></thead>
                <tbody>{current.listing.entries.map((entry, index) => (
                  <tr key={entry.name}>
                    <td style={{ overflowWrap: "anywhere" }}>
                      {entry.directory ? <Button size="sm" disabled={busy || Boolean(saving) || current.segments.length === 8}
                        aria-label={table.open(entry.name)}
                        onClick={() => void read([...current.segments, entry.name])}>{entry.name}</Button> : entry.name}
                    </td>
                    <td>{entry.directory ? table.folder : table.file}</td>
                    <td className="tabular">{entry.bytes === null ? "—" : formatBytes(entry.bytes)}</td>
                    <td>
                      {!entry.directory && (entry.bytes === null ? labels.unknownSize
                        : entry.bytes > MAX_SAVE_BYTES ? labels.tooLarge
                        : <Button size="sm" disabled={busy || Boolean(saving)} aria-label={labels.saveNamed(entry.name)}
                          onClick={() => void save(index)}>{labels.save}</Button>)}
                    </td>
                  </tr>
                ))}</tbody>
              </table>
            )}
          </>
        )}
      </section>
    </div>
  );
}

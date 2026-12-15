// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface Note {
  title: string | null;
  folder: string | null;
  snippet: string | null;
  modifiedUnixMs: number | null;
  protected: boolean;
}
interface Listing { entries: Note[]; limited: boolean }

export function BackupNotes({ token, disabled }: { readonly token: string; readonly disabled: boolean }) {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).backupNotes;
  const [listing, setListing] = useState<Listing>();
  const [busy, setBusy] = useState(false);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string>();
  const term = query.trim().toLocaleLowerCase(locale);
  const rows = listing?.entries.filter(note => !term || (!note.protected &&
    [note.title, note.folder, note.snippet].some(text => text?.toLocaleLowerCase(locale).includes(term))));
  const formatter = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });

  async function load() {
    if (busy || disabled) return;
    setBusy(true);
    setError(undefined);
    try {
      setListing(await invoke<Listing>("read_backup_notes", { token }));
      setQuery("");
    } catch (cause) {
      setListing(undefined);
      setError(cause === "missing" ? labels.missing : cause === "unsupported" ? labels.unsupported : labels.failed);
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={busy}>
      <Button variant="quiet" disabled={busy || disabled} onClick={() => void load()}>{labels.read}</Button>
      {listing && listing.entries.length > 0 && (
        <div className="filter-row">
          <input type="search" className="input" aria-label={labels.search} placeholder={labels.search}
            maxLength={160} value={query} onChange={event => setQuery(event.currentTarget.value)} />
        </div>
      )}
      <p className="page-sub" role="status">{busy ? labels.loading : error ?? (rows ?
        rows.length > 0 ? labels.count(rows.length) : listing?.entries.length ? labels.noMatches : labels.empty : undefined)}</p>
      {listing?.limited && <p className="page-sub">{labels.limited}</p>}
      {rows && rows.length > 0 && (
        <div style={{ maxHeight: "20rem", overflow: "auto" }}>
          <table className="data-table" aria-label={labels.title}>
            <thead><tr><th scope="col">{labels.name}</th><th scope="col">{labels.folder}</th>
              <th scope="col">{labels.modified}</th><th scope="col">{labels.snippet}</th></tr></thead>
            <tbody>{rows.map((note, index) => (
              <tr key={index}>
                <td style={{ overflowWrap: "anywhere" }}>{note.protected ? labels.locked : note.title || labels.untitled}</td>
                <td style={{ overflowWrap: "anywhere" }}>{note.folder ?? "—"}</td>
                <td>{note.modifiedUnixMs ? formatter.format(note.modifiedUnixMs) : "—"}</td>
                <td style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{note.snippet ?? "—"}</td>
              </tr>
            ))}</tbody>
          </table>
        </div>
      )}
    </section>
  );
}

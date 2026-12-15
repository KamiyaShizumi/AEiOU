// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface Contact {
  id: string;
  name: string;
  organization: string;
  phones: string[];
  emails: string[];
}
interface ContactsPage { entries: Contact[]; total: number; page_size: number }
interface ExportReceipt { name: string; count: number }

export function BackupContacts({ token, encrypted, disabled, onBusyChange }: {
  token: string;
  encrypted: boolean;
  disabled: boolean;
  onBusyChange: (busy: boolean) => void;
}) {
  const { locale } = useI18n();
  const words = workflowCopy(locale);
  const label = words.encryptedContacts;
  const title = encrypted ? label.title : words.contacts.title;
  const [opened, setOpened] = useState(encrypted);
  const [data, setData] = useState<ContactsPage>();
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [selection, setSelection] = useState<ReadonlySet<string>>(new Set());
  const [loading, setLoading] = useState(encrypted);
  const [exporting, setExporting] = useState(false);
  const [feedback, setFeedback] = useState<string>();
  const mounted = useRef(false);
  const requestPending = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    if (!opened) return;
    let stale = false;
    let timer: ReturnType<typeof setTimeout>;
    setLoading(true);
    setFeedback(undefined);
    function fetchPage() {
      invoke<ContactsPage>("backup_contacts_page", { token, encrypted, query, page })
        .then(value => {
          if (stale) return;
          setData(value);
          setLoading(false);
        })
        .catch(reason => {
          if (stale) return;
          if (reason === "busy") { timer = setTimeout(fetchPage, 160); return; }
          setData(undefined);
          setLoading(false);
          setFeedback(reason === "missing" ? label.missing : reason === "unsupported" ? label.unsupported
            : reason === "too_large" ? label.tooLarge : label.failed);
        });
    }
    timer = setTimeout(fetchPage, query ? 180 : 0);
    return () => { stale = true; clearTimeout(timer); };
  }, [token, encrypted, opened, query, page, label.missing, label.unsupported, label.tooLarge, label.failed]);

  async function save(format: "vcard" | "csv") {
    if (!data || loading || disabled || requestPending.current || !exportCount) return;
    requestPending.current = true;
    setExporting(true);
    onBusyChange(true);
    setFeedback(undefined);
    try {
      const scope = selection.size ? { kind: "selected", ids: [...selection] } : { kind: "matching", query };
      const result = await invoke<ExportReceipt | null>("export_backup_contact_cards", {
        token, encrypted, scope, format, simplifiedChinese: locale === "zh-CN",
      });
      if (mounted.current) setFeedback(result ? label.saved(result.name, result.count) : label.cancelled);
    } catch (reason) {
      if (mounted.current) setFeedback(reason === "exists" ? label.exists
        : reason === "destination" ? label.invalidDestination : label.exportFailed);
    } finally {
      requestPending.current = false;
      if (mounted.current) setExporting(false);
      onBusyChange(false);
    }
  }

  const locked = disabled || loading || exporting;
  const exportCount = selection.size || data?.total || 0;
  const start = page * (data?.page_size ?? 0);
  const range = data?.total ? label.range(start + 1, start + data.entries.length, data.total) : undefined;

  return (
    <section className="section-block" aria-label={title} aria-busy={loading || exporting}>
      {!opened && <Button variant="quiet" disabled={disabled} onClick={() => setOpened(true)}>{words.contacts.action}</Button>}
      {opened && <div className="filter-row">
        <input className="input" type="search" aria-label={label.search} placeholder={label.search}
          maxLength={160} value={query} disabled={disabled || exporting}
          onChange={event => { setLoading(true); setQuery(event.currentTarget.value); setPage(0); }} />
        {range && !loading && <span className="page-sub" role="status">{range}</span>}
      </div>}
      {opened && <p className="page-sub" role="status">
        {loading ? label.reading : exporting ? label.exporting
          : feedback ?? (data?.total === 0 ? query.trim() ? label.noMatches : label.empty : undefined)}
      </p>}
      {data && !loading && (data.entries.length > 0 || selection.size > 0) && <>
        <p className="page-sub">{label.plaintextNote}</p>
        <div className="filter-row">
          <span className="page-sub">{selection.size ? label.selectedCount(selection.size) : label.exportMatches(data.total)}</span>
          {selection.size > 0 && <Button size="sm" variant="quiet" disabled={locked}
            onClick={() => setSelection(new Set())}>{label.clearSelection}</Button>}
          <Button size="sm" disabled={locked || !exportCount} onClick={() => void save("vcard")}>{label.exportVcard}</Button>
          <Button size="sm" variant="quiet" disabled={locked || !exportCount} onClick={() => void save("csv")}>{label.exportCsv}</Button>
        </div>
      </>}
      {data && !loading && data.entries.length > 0 && <>
        <div style={{ maxHeight: "22rem", overflow: "auto" }}>
          <table className="data-table" aria-label={title}>
            <thead><tr><th scope="col">{label.select}</th><th scope="col">{label.name}</th>
              <th scope="col">{label.organization}</th><th scope="col">{label.phone}</th><th scope="col">{label.email}</th></tr></thead>
            <tbody>{data.entries.map(contact => (
              <tr key={contact.id}>
                <td><input type="checkbox" aria-label={label.selectNamed(contact.name || contact.organization
                  || contact.phones[0] || contact.emails[0] || label.name)}
                  checked={selection.has(contact.id)} disabled={locked}
                  onChange={event => {
                    const checked = event.currentTarget.checked;
                    setSelection(previous => {
                      const next = new Set(previous);
                      if (checked) next.add(contact.id); else next.delete(contact.id);
                      return next;
                    });
                  }} /></td>
                <td style={{ overflowWrap: "anywhere" }}>{contact.name || "—"}</td>
                <td style={{ overflowWrap: "anywhere" }}>{contact.organization || "—"}</td>
                <td style={{ overflowWrap: "anywhere" }}>
                  {contact.phones.length ? contact.phones.map((value, index) => <div key={index}>{value}</div>) : "—"}
                </td>
                <td style={{ overflowWrap: "anywhere" }}>
                  {contact.emails.length ? contact.emails.map((value, index) => <div key={index}>{value}</div>) : "—"}
                </td>
              </tr>
            ))}</tbody>
          </table>
        </div>
        <div className="filter-row">
          <Button size="sm" variant="quiet" disabled={locked || page === 0} onClick={() => { setLoading(true); setPage(page - 1); }}>{label.previous}</Button>
          <Button size="sm" variant="quiet" disabled={locked || start + data.page_size >= data.total}
            onClick={() => { setLoading(true); setPage(page + 1); }}>{label.next}</Button>
        </div>
      </>}
    </section>
  );
}

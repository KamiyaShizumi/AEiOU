// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

type AttachmentStatus = "available" | "missing" | "corrupt" | "too_large" | "unsupported";
type AttachmentOutcome = "saved" | "exists" | "missing" | "corrupt" | "too_large" | "unsupported" | "cancelled" | "failed";

interface MessageAttachment {
  id: number;
  name: string;
  mimeType: string;
  sizeBytes: number | null;
  status: AttachmentStatus;
  previewable: boolean;
}

interface MessageRow {
  id: number;
  text: string;
  contact: string;
  outgoing: boolean;
  service: string | null;
  timeUnixMs: number | null;
  truncated: boolean;
  attachmentCount: number;
  attachmentOnly: boolean;
  attachments: MessageAttachment[];
}

interface MessagePage {
  entries: MessageRow[];
  total: number;
  totalAll: number;
  page: number;
  pageSize: number;
  hasAttachmentMetadata: boolean;
}

interface ExportReceipt { name: string; count: number; sha256: string }
interface AttachmentExportRow { messageId: number; attachmentId: number; name: string; status: AttachmentOutcome }
interface AttachmentExportResult { cancelled: boolean; items: AttachmentExportRow[] }

export function BackupMessages({
  token,
  encrypted = false,
  autoLoad = false,
  disabled,
  onBusyChange,
}: {
  readonly token: string;
  readonly encrypted?: boolean;
  readonly autoLoad?: boolean;
  readonly disabled: boolean;
  readonly onBusyChange?: (busy: boolean) => void;
}) {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).backupMessages;
  const [opened, setOpened] = useState(autoLoad);
  const [pageData, setPageData] = useState<MessagePage>();
  const [query, setQuery] = useState("");
  const [pageNumber, setPageNumber] = useState(0);
  const [picks, setPicks] = useState<ReadonlySet<number>>(new Set());
  const [attPicks, setAttPicks] = useState<ReadonlyMap<string, { messageId: number; attachmentId: number }>>(new Map());
  const [preview, setPreview] = useState<{ url: string; name: string }>();
  const [attExportResult, setAttExportResult] = useState<AttachmentExportResult>();
  const [working, setWorking] = useState<"loading" | "exporting" | "preview" | "exportAttachments">();
  const [stoppingAtt, setStoppingAtt] = useState(false);
  const [status, setStatus] = useState<string>();
  const [exportStatus, setExportStatus] = useState<string>();

  const mounted = useRef(true);
  const activeAttOp = useRef<string | undefined>(undefined);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (activeAttOp.current) {
        void invoke("cancel_backup_batch", { operation: activeAttOp.current }).catch(() => {});
      }
    };
  }, []);

  useEffect(() => () => { if (preview) URL.revokeObjectURL(preview.url); }, [preview]);

  useEffect(() => {
    if (!opened) return;
    let stale = false;
    let pending: ReturnType<typeof setTimeout> | undefined;
    setWorking("loading");
    setStatus(undefined);

    function fetchPage() {
      invoke<MessagePage>("backup_messages_page", {
        token, encrypted, query, page: pageNumber,
      })
        .then((res) => {
          if (stale) return;
          setPageData(res);
          setWorking(undefined);
        })
        .catch((reason) => {
          if (stale) return;
          if (reason === "busy") {
            pending = setTimeout(fetchPage, 160);
            return;
          }
          setPageData(undefined);
          setWorking(undefined);
          setStatus(
            reason === "missing" ? labels.missing
              : reason === "damaged" ? labels.damaged
              : reason === "unsupported" ? labels.unsupported
              : reason === "too_large" ? labels.tooLarge
              : labels.failed,
          );
        });
    }

    pending = setTimeout(fetchPage, 120);
    return () => {
      stale = true;
      if (pending) clearTimeout(pending);
    };
  }, [token, encrypted, opened, query, pageNumber]);

  const formatter = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });
  const locked = disabled || working !== undefined;

  function toggle(id: number, checked: boolean) {
    setPicks((prev) => {
      const next = new Set(prev);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  function attKey(messageId: number, attachmentId: number) {
    return `${messageId}:${attachmentId}`;
  }

  function toggleAttachment(messageId: number, attachmentId: number, checked: boolean) {
    const key = attKey(messageId, attachmentId);
    setAttPicks((prev) => {
      const next = new Map(prev);
      if (checked) next.set(key, { messageId, attachmentId });
      else next.delete(key);
      return next;
    });
  }

  async function exportSelected(format: "csv" | "txt") {
    if (locked || picks.size === 0) return;
    setWorking("exporting");
    onBusyChange?.(true);
    setExportStatus(undefined);
    try {
      const receipt = await invoke<ExportReceipt | null>("export_backup_messages", {
        token, encrypted, ids: [...picks], format, simplifiedChinese: locale === "zh-CN",
      });
      if (!mounted.current) return;
      setExportStatus(receipt ? labels.saved(receipt.name, receipt.count) : labels.cancelled);
    } catch (reason) {
      if (!mounted.current) return;
      setExportStatus(
        reason === "exists" ? labels.exists
          : reason === "destination" ? labels.invalidDestination
          : labels.exportFailed,
      );
    } finally {
      if (mounted.current) {
        setWorking(undefined);
        onBusyChange?.(false);
      }
    }
  }

  async function previewAttachment(messageId: number, att: MessageAttachment) {
    if (locked) return;
    setWorking("preview");
    setPreview(undefined);
    setExportStatus(undefined);
    try {
      const bytes = await invoke<ArrayBuffer>("preview_backup_message_attachment", {
        token, encrypted, messageId, attachmentId: att.id,
      });
      if (!mounted.current) return;
      setPreview({ url: URL.createObjectURL(new Blob([bytes], { type: "image/png" })), name: att.name });
    } catch (reason) {
      if (!mounted.current) return;
      setExportStatus(reason === "too_large" ? labels.previewTooLarge : labels.previewFailed);
    } finally {
      if (mounted.current) setWorking(undefined);
    }
  }

  async function exportSelectedAttachments() {
    if (locked || attPicks.size === 0 || activeAttOp.current) return;
    const operation = crypto.randomUUID();
    activeAttOp.current = operation;
    setWorking("exportAttachments");
    setStoppingAtt(false);
    onBusyChange?.(true);
    setExportStatus(undefined);
    setAttExportResult(undefined);
    try {
      const res = await invoke<AttachmentExportResult | null>("export_backup_message_attachments", {
        token,
        encrypted,
        items: [...attPicks.values()],
        operation,
        simplifiedChinese: locale === "zh-CN",
      });
      if (!mounted.current || activeAttOp.current !== operation) return;
      if (res) {
        setAttExportResult(res);
        const saved = res.items.filter((i) => i.status === "saved").length;
        setExportStatus(
          res.cancelled
            ? labels.attachmentExportCancelledSummary(saved, res.items.length)
            : labels.attachmentExportSummary(saved, res.items.length),
        );
      } else {
        setExportStatus(labels.attachmentExportCancelled);
      }
    } catch (reason) {
      if (mounted.current && activeAttOp.current === operation) {
        setExportStatus(reason === "destination" ? labels.invalidDestination : labels.exportFailed);
      }
    } finally {
      if (activeAttOp.current === operation) {
        activeAttOp.current = undefined;
        setWorking(undefined);
        setStoppingAtt(false);
        onBusyChange?.(false);
      }
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={Boolean(working)}>
      {!autoLoad && (
        <Button
          variant="quiet"
          disabled={locked}
          onClick={() => {
            setOpened(true);
            setPageNumber(0);
            setPicks(new Set());
            setAttPicks(new Map());
            setAttExportResult(undefined);
            setPreview(undefined);
            setExportStatus(undefined);
          }}
        >
          {labels.read}
        </Button>
      )}
      {opened && <p className="page-sub">{labels.attachmentNote}</p>}
      <p className="page-sub" role="status">
        {working === "loading" ? labels.loading
          : working === "exporting" ? labels.exporting
          : working === "exportAttachments" ? (stoppingAtt ? labels.stoppingAttachments : labels.exportingAttachments)
          : status ?? (pageData
            ? pageData.totalAll === 0 ? labels.empty
              : pageData.total === 0 ? labels.noMatches
              : labels.count(pageData.total)
            : undefined)}
      </p>
      {exportStatus && <p className="page-sub" role="status">{exportStatus}</p>}

      {opened && pageData && pageData.totalAll > 0 && (
        <>
          <p className="page-sub">{labels.plaintextNote}</p>
          <div className="filter-row">
            <input
              type="search"
              className="input"
              aria-label={labels.search}
              placeholder={labels.search}
              maxLength={160}
              value={query}
              onChange={(event) => {
                setQuery(event.currentTarget.value);
                setPageNumber(0);
              }}
            />
          </div>

          <div className="filter-row">
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || pageData.page === 0}
              onClick={() => setPageNumber((p) => Math.max(0, p - 1))}
            >
              {labels.prevPage}
            </Button>
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || (pageData.page + 1) * pageData.pageSize >= pageData.total}
              onClick={() => setPageNumber((p) => p + 1)}
            >
              {labels.nextPage}
            </Button>
            {pageData.total > 0 && (
              <span className="page-sub">
                {labels.locate(
                  pageData.page * pageData.pageSize + 1,
                  pageData.page * pageData.pageSize + pageData.entries.length,
                  pageData.total,
                )}
              </span>
            )}
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || pageData.entries.length === 0}
              onClick={() => setPicks((prev) => {
                const next = new Set(prev);
                for (const row of pageData.entries) next.add(row.id);
                return next;
              })}
            >
              {labels.selectPage}
            </Button>
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || picks.size === 0}
              onClick={() => setPicks(new Set())}
            >
              {labels.clearSelection}
            </Button>
            <span className="page-sub">{labels.selectedCount(picks.size)}</span>
            <Button size="sm" disabled={locked || picks.size === 0} onClick={() => void exportSelected("csv")}>
              {labels.exportCsv}
            </Button>
            <Button size="sm" variant="quiet" disabled={locked || picks.size === 0} onClick={() => void exportSelected("txt")}>
              {labels.exportTxt}
            </Button>
          </div>

          <div className="filter-row">
            <span className="page-sub">{labels.selectedAttachments(attPicks.size)}</span>
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || attPicks.size === 0}
              onClick={() => setAttPicks(new Map())}
            >
              {labels.clearAttachments}
            </Button>
            <Button
              size="sm"
              disabled={locked || attPicks.size === 0}
              onClick={() => void exportSelectedAttachments()}
            >
              {labels.exportAttachments}
            </Button>
            {working === "exportAttachments" && (
              <Button
                size="sm"
                variant="quiet"
                disabled={stoppingAtt}
                onClick={() => {
                  if (activeAttOp.current) {
                    setStoppingAtt(true);
                    void invoke("cancel_backup_batch", { operation: activeAttOp.current }).catch(() => {});
                  }
                }}
              >
                {labels.cancelAttachmentExport}
              </Button>
            )}
          </div>

          {preview && (
            <div className="section-block" style={{ display: "flex", alignItems: "center", gap: "0.75rem" }}>
              <img
                src={preview.url}
                alt={preview.name}
                style={{ maxWidth: "12rem", maxHeight: "12rem", objectFit: "contain", borderRadius: "4px" }}
              />
              <div>
                <p className="page-sub">{preview.name}</p>
                <Button size="sm" variant="quiet" onClick={() => setPreview(undefined)}>
                  {labels.closePreview}
                </Button>
              </div>
            </div>
          )}

          {pageData.entries.length > 0 && (
            <div style={{ maxHeight: "26rem", overflow: "auto" }}>
              <table className="data-table" aria-label={labels.title}>
                <thead>
                  <tr>
                    <th scope="col">{labels.select}</th>
                    <th scope="col">{labels.time}</th>
                    <th scope="col">{labels.direction}</th>
                    <th scope="col">{labels.contact}</th>
                    <th scope="col">{labels.attachments}</th>
                    <th scope="col">{labels.text}</th>
                  </tr>
                </thead>
                <tbody>
                  {pageData.entries.map((message) => (
                    <tr key={message.id}>
                      <td>
                        <input
                          type="checkbox"
                          aria-label={labels.selectNamed(message.id)}
                          checked={picks.has(message.id)}
                          disabled={locked}
                          onChange={(e) => toggle(message.id, e.currentTarget.checked)}
                        />
                      </td>
                      <td>{message.timeUnixMs ? formatter.format(message.timeUnixMs) : "—"}</td>
                      <td>{[message.outgoing ? labels.sent : labels.received, message.service].filter(Boolean).join(" / ")}</td>
                      <td style={{ overflowWrap: "anywhere" }}>{message.contact || "—"}</td>
                      <td>
                        {message.attachments.length > 0 ? (
                          <ul style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: "0.35rem" }}>
                            {message.attachments.map((att) => (
                              <li key={att.id} style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: "0.4rem" }}>
                                <input
                                  type="checkbox"
                                  aria-label={labels.selectAttachmentNamed(att.name, att.id)}
                                  checked={attPicks.has(attKey(message.id, att.id))}
                                  disabled={locked}
                                  onChange={(e) => toggleAttachment(message.id, att.id, e.currentTarget.checked)}
                                />
                                <span style={{ overflowWrap: "anywhere" }}>{att.name}</span>
                                <span className="page-sub">
                                  {[
                                    att.mimeType || undefined,
                                    att.sizeBytes !== null ? formatBytes(att.sizeBytes) : undefined,
                                    labels.attachmentStatuses[att.status] ?? att.status,
                                  ].filter(Boolean).join(" · ")}
                                </span>
                                {att.previewable ? (
                                  <Button
                                    size="sm"
                                    variant="quiet"
                                    disabled={locked}
                                    aria-label={labels.previewAttachmentNamed(att.name, att.id)}
                                    onClick={() => void previewAttachment(message.id, att)}
                                  >
                                    {labels.previewAttachment}
                                  </Button>
                                ) : att.status === "available" ? (
                                  <span className="page-sub">{labels.attachmentOriginalOnly}</span>
                                ) : null}
                              </li>
                            ))}
                          </ul>
                        ) : message.attachmentCount > 0 ? (
                          labels.attachmentBadge(message.attachmentCount)
                        ) : "—"}
                      </td>
                      <td style={{ overflowWrap: "anywhere", whiteSpace: "pre-wrap" }}>
                        {message.attachmentOnly ? labels.attachmentOnly : (
                          <>
                            {message.text}{message.truncated && "…"}
                          </>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {attExportResult && (
            <table className="data-table" aria-label={labels.attachmentExportResult}>
              <thead>
                <tr>
                  <th scope="col">{labels.attachments}</th>
                  <th scope="col">{labels.attachmentExportResult}</th>
                </tr>
              </thead>
              <tbody>
                {attExportResult.items.map((item) => (
                  <tr key={`${item.messageId}:${item.attachmentId}`}>
                    <td style={{ overflowWrap: "anywhere" }}>{item.name}</td>
                    <td>{labels.attachmentOutcomes[item.status] ?? item.status}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      )}
    </section>
  );
}

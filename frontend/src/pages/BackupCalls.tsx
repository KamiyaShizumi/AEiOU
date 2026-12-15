// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface CallRow {
  id: number;
  address: string;
  name: string;
  direction: "outgoing" | "incoming" | "missed";
  answered: boolean;
  durationSeconds: number;
  service: string;
  timeUnixMs: number | null;
}
interface CallPage {
  entries: CallRow[];
  total: number;
  totalAll: number;
  page: number;
  pageSize: number;
}
interface ExportReceipt { name: string; count: number; sha256: string }

function formatDuration(seconds: number) {
  const mins = Math.floor(seconds / 60);
  const secs = seconds % 60;
  return mins > 0 ? `${mins}m ${secs}s` : `${secs}s`;
}

export function BackupCalls({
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
  const labels = workflowCopy(locale).backupCalls;
  const [opened, setOpened] = useState(autoLoad);
  const [pageData, setPageData] = useState<CallPage>();
  const [query, setQuery] = useState("");
  const [pageNumber, setPageNumber] = useState(0);
  const [picks, setPicks] = useState<ReadonlySet<number>>(new Set());
  const [working, setWorking] = useState<"loading" | "exporting">();
  const [status, setStatus] = useState<string>();
  const [exportStatus, setExportStatus] = useState<string>();

  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    if (!opened) return;
    let stale = false;
    let pending: ReturnType<typeof setTimeout> | undefined;
    setWorking("loading");
    setStatus(undefined);

    function fetchPage() {
      invoke<CallPage>("backup_calls_page", {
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

  async function exportSelected(format: "csv" | "txt") {
    if (locked || picks.size === 0) return;
    setWorking("exporting");
    onBusyChange?.(true);
    setExportStatus(undefined);
    try {
      const receipt = await invoke<ExportReceipt | null>("export_backup_calls", {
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
            setExportStatus(undefined);
          }}
        >
          {labels.read}
        </Button>
      )}
      <p className="page-sub" role="status">
        {working === "loading" ? labels.loading
          : working === "exporting" ? labels.exporting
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

          {pageData.entries.length > 0 && (
            <div style={{ maxHeight: "22rem", overflow: "auto" }}>
              <table className="data-table" aria-label={labels.title}>
                <thead>
                  <tr>
                    <th scope="col">{labels.select}</th>
                    <th scope="col">{labels.time}</th>
                    <th scope="col">{labels.direction}</th>
                    <th scope="col">{labels.duration}</th>
                    <th scope="col">{labels.service}</th>
                    <th scope="col">{labels.address}</th>
                    <th scope="col">{labels.name}</th>
                  </tr>
                </thead>
                <tbody>
                  {pageData.entries.map((call) => (
                    <tr key={call.id}>
                      <td>
                        <input
                          type="checkbox"
                          aria-label={labels.selectNamed(call.id)}
                          checked={picks.has(call.id)}
                          disabled={locked}
                          onChange={(e) => toggle(call.id, e.currentTarget.checked)}
                        />
                      </td>
                      <td>{call.timeUnixMs ? formatter.format(call.timeUnixMs) : "—"}</td>
                      <td>{labels[call.direction]}</td>
                      <td>{formatDuration(call.durationSeconds)}</td>
                      <td>{call.service || "—"}</td>
                      <td style={{ overflowWrap: "anywhere" }}>{call.address || "—"}</td>
                      <td style={{ overflowWrap: "anywhere" }}>{call.name || "—"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </section>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface Listing {
  token: string;
  reportId: string;
  rootName: string;
  entries: { name: string; folder: boolean; bytes: number | null; modified: number | null }[];
  limited: boolean;
  skipped: boolean;
}

interface SavedReport { name: string; entries: number; partial: boolean }

export function LocalDirectoryBrowser() {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).directory;
  const [current, setCurrent] = useState<{ listing: Listing; segments: string[] }>();
  const [busy, setBusy] = useState<"navigation" | "report">();
  const [feedback, setFeedback] = useState<string>();
  const dates = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });

  async function navigate(segments?: string[]) {
    if (busy) return;
    setBusy("navigation");
    setFeedback(undefined);
    try {
      if (segments && current) {
        const listing = await invoke<Listing>("browse_local_directory", { token: current.listing.token, segments });
        setCurrent({ listing, segments });
      } else {
        const listing = await invoke<Listing | null>("choose_local_directory", { simplifiedChinese: locale === "zh-CN" });
        if (listing) setCurrent({ listing, segments: [] });
      }
    } catch (error) {
      setFeedback(error === "expired" ? labels.expired : error === "busy" ? labels.busy : labels.failed);
    } finally {
      setBusy(undefined);
    }
  }

  async function saveReport() {
    if (busy || !current) return;
    setBusy("report");
    setFeedback(undefined);
    try {
      const report = await invoke<SavedReport | null>("export_local_directory_report", {
        reportId: current.listing.reportId, simplifiedChinese: locale === "zh-CN",
      });
      if (report) {
        const message = labels.reportSaved(report.name, report.entries);
        setFeedback(report.partial ? `${message} ${labels.partialReport}` : message);
      }
    } catch (error) {
      setFeedback(error === "exists" ? labels.reportExists : error === "expired" ? labels.expired
        : error === "busy" ? labels.busy : labels.reportFailed);
    } finally {
      setBusy(undefined);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={Boolean(busy)}>
      <h2 className="section-heading">{labels.title}</h2>
      <div className="filter-row">
        <Button variant="quiet" disabled={Boolean(busy)} onClick={() => void navigate()}>{labels.choose}</Button>
        {current && current.segments.length > 0 &&
          <Button variant="quiet" disabled={Boolean(busy)} onClick={() => void navigate(current.segments.slice(0, -1))}>{labels.up}</Button>}
        {current && <Button variant="quiet" disabled={Boolean(busy)} onClick={() => void saveReport()}>{labels.saveReport}</Button>}
      </div>
      {current && <p className="page-sub">{labels.reportHelp}</p>}
      <p role="status" className="page-sub">{busy === "navigation" ? labels.loading : busy === "report" ? labels.savingReport : feedback}</p>
      {current && (
        <>
          <p className="page-sub" style={{ overflowWrap: "anywhere" }}>
            {[current.listing.rootName, ...current.segments].join(" / ")}
          </p>
          {(current.listing.skipped || current.listing.limited) && (
            <p role="status" className="page-sub">
              {[current.listing.skipped && labels.skipped, current.listing.limited && labels.limited].filter(Boolean).join(" ")}
            </p>
          )}
          {current.listing.entries.length === 0 ? <p className="page-sub">{labels.empty}</p> : (
            <table className="data-table" aria-label={labels.title}>
              <thead><tr><th scope="col">{labels.name}</th><th scope="col">{labels.kind}</th>
                <th scope="col">{labels.size}</th><th scope="col">{labels.modified}</th></tr></thead>
              <tbody>{current.listing.entries.map(entry => (
                <tr key={entry.name}>
                  <td style={{ overflowWrap: "anywhere" }}>
                    {entry.folder
                      ? <Button size="sm" variant="quiet" disabled={Boolean(busy)} aria-label={labels.open(entry.name)}
                          onClick={() => void navigate([...current.segments, entry.name])}>{entry.name}</Button>
                      : entry.name}
                  </td>
                  <td>{entry.folder ? labels.folder : labels.file}</td>
                  <td className="tabular">{entry.bytes === null ? "—" : formatBytes(entry.bytes)}</td>
                  <td className="tabular">{entry.modified === null ? "—" : dates.format(entry.modified * 1000)}</td>
                </tr>
              ))}</tbody>
            </table>
          )}
        </>
      )}
    </section>
  );
}

interface Converted {
  name: string;
  width: number;
  height: number;
}

interface BatchResult { source: string; converted: Converted | null; error: string | null }

export function LocalHeicConverter() {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).conversion;
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<string>();
  const [results, setResults] = useState<BatchResult[]>();
  function errorMessage(error: unknown) {
    return error === "decoder_unavailable" ? labels.decoder
      : error === "invalid_image" ? labels.invalid
      : error === "unsupported" ? labels.unsupported
      : error === "too_large" ? labels.large
      : error === "exists" ? labels.exists
      : error === "invalid_output" ? labels.output
      : error === "too_many" ? labels.tooMany
      : error === "busy" ? labels.busy : labels.failed;
  }

  async function convert() {
    if (busy) return;
    setBusy(true);
    setFeedback(undefined);
    try {
      const image = await invoke<Converted | null>("convert_local_heic", { simplifiedChinese: locale === "zh-CN" });
      if (image) setFeedback(labels.success(image.name, image.width, image.height));
    } catch (error) {
      setFeedback(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }

  async function convertBatch() {
    if (busy) return;
    setBusy(true);
    setFeedback(undefined);
    setResults(undefined);
    try {
      const result = await invoke<BatchResult[] | null>("convert_local_heic_batch", { simplifiedChinese: locale === "zh-CN" });
      if (result) {
        setResults(result);
        setFeedback(labels.batchSummary(result.filter(item => item.converted).length, result.length));
      } else {
        setFeedback(labels.cancelled);
      }
    } catch (error) {
      setFeedback(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={busy}>
      <h2 className="section-heading">{labels.title}</h2>
      <p className="page-sub">{labels.help}</p>
      <div className="filter-row">
        <Button variant="quiet" disabled={busy} onClick={() => void convert()}>{labels.choose}</Button>
        <Button variant="quiet" disabled={busy} onClick={() => void convertBatch()}>{labels.batch}</Button>
      </div>
      <p role="status" className="page-sub" style={{ overflowWrap: "anywhere" }}>{busy ? labels.working : feedback}</p>
      {results && (
        <table className="data-table" aria-label={labels.batch}>
          <thead><tr><th scope="col">{labels.input}</th><th scope="col">{labels.result}</th></tr></thead>
          <tbody>{results.map((item, index) => (
            <tr key={index}>
              <td style={{ overflowWrap: "anywhere" }}>{item.source}</td>
              <td style={{ overflowWrap: "anywhere" }}>{item.converted
                ? labels.success(item.converted.name, item.converted.width, item.converted.height)
                : item.error === "exists" ? labels.collision : errorMessage(item.error)}</td>
            </tr>
          ))}</tbody>
        </table>
      )}
    </section>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from "react";
import {
  cancelPreviewExport, exportPreviewPhotos, listPreviewPhotos, type PhotoExportResult, type PreviewPhoto,
} from "../backend/photoPreview.ts";
import { formatBytes } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { Segmented } from "../ui/Segmented.tsx";

type ExportState =
  | { phase: "idle" | "running" | "cancelling" | "cancel_failed" | "cancelled" | "failed" }
  | { phase: "complete"; result: PhotoExportResult };

export function PhotoPreviewPage() {
  const { t } = useI18n();
  const label = t.photos;
  const [photos, setPhotos] = useState<readonly PreviewPhoto[] | undefined>();
  const [loadFailed, setLoadFailed] = useState(false);
  const [folder, setFolder] = useState<"all" | PreviewPhoto["album"]>("all");
  const [selection, setSelection] = useState<readonly number[]>([]);
  const [job, setJob] = useState<ExportState>({ phase: "idle" });
  const running = job.phase === "running" || job.phase === "cancelling" || job.phase === "cancel_failed";

  useEffect(() => {
    let active = true;
    void listPreviewPhotos().then(
      items => { if (active) setPhotos(items); },
      () => { if (active) setLoadFailed(true); },
    );
    return () => { active = false; };
  }, []);

  async function start() {
    setJob({ phase: "running" });
    try {
      const result = await exportPreviewPhotos(selection);
      setJob({ phase: "complete", result });
    } catch (error) {
      setJob({ phase: error === "cancelled" ? "cancelled" : "failed" });
    }
  }

  async function cancel() {
    setJob({ phase: "cancelling" });
    try {
      await cancelPreviewExport();
    } catch {
      setJob(previous => previous.phase === "cancelling" ? { phase: "cancel_failed" } : previous);
    }
  }

  const visible = photos?.filter(photo => folder === "all" || photo.album === folder);
  const status = {
    idle: "",
    running: label.busy,
    cancelling: label.cancelling,
    cancel_failed: label.cancelFailed,
    cancelled: label.cancelled,
    failed: label.exportFailed,
    complete: job.phase === "complete" ? label.completed(job.result.files.length) : "",
  }[job.phase];

  return (
    <>
      <header className="page-header">
        <h1 className="page-title">{label.title}</h1>
        <p className="page-sub">{label.preview}</p>
      </header>

      {loadFailed && <p role="status">{label.loadFailed}</p>}
      {visible && (
        <section aria-label={label.title}>
          <div className="filter-row">
            <Segmented
              ariaLabel={label.album}
              options={[
                { value: "all", label: label.all },
                { value: "camera", label: label.camera },
                { value: "shared", label: label.shared },
              ]}
              value={folder}
              onChange={setFolder}
            />
            <span className="page-sub">{label.selected(selection.length)}</span>
          </div>
          <table className="data-table">
            <thead><tr><th>{label.name}</th><th>{label.album}</th><th>{label.size}</th></tr></thead>
            <tbody>
              {visible.map(photo => (
                <tr key={photo.id}>
                  <td>
                    <label>
                      <input
                        type="checkbox"
                        aria-label={label.select(photo.name, label[photo.album])}
                        checked={selection.includes(photo.id)}
                        disabled={running}
                        onChange={event => {
                          const checked = event.target.checked;
                          setSelection(previous => checked
                            ? [...previous, photo.id]
                            : previous.filter(id => id !== photo.id));
                        }}
                      />
                      {" "}{photo.name}
                    </label>
                  </td>
                  <td>{label[photo.album]}</td>
                  <td className="tabular">{formatBytes(photo.bytes)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="overview-actions">
            <Button variant="primary" disabled={running || !selection.length} onClick={() => void start()}>
              {label.start}
            </Button>
            {running && (
              <Button variant="quiet" disabled={job.phase === "cancelling"} onClick={() => void cancel()}>
                {label.cancel}
              </Button>
            )}
          </div>
        </section>
      )}
      <p className="page-sub" role="status">{status}</p>
      {job.phase === "complete" && (
        <p className="page-sub" style={{ overflowWrap: "anywhere" }}>{job.result.directory}</p>
      )}
    </>
  );
}

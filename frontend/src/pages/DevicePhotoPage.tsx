// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { formatBytes } from "../backend/format.ts";
import {
  cancelDeviceExport, checkLivePhotos, choosePhotoDestination, exportDevicePhotos, listDevicePhotos,
  type DeviceExportProgress, type DeviceExportSummary, type DeviceMediaIndex, type ExportFolder,
  type LivePhotoCheck, type LivePhotoPair,
} from "../backend/photoPreview.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { DeviceMediaTable } from "./DeviceMediaTable.tsx";
import { LivePhotoControls } from "./LivePhotoControls.tsx";

type ReadState =
  | { phase: "idle" | "reading" }
  | { phase: "failed"; error: unknown }
  | { phase: "ready"; index: DeviceMediaIndex };

export function DevicePhotoPage({ device, isDesktop, synthetic }: {
  readonly device?: DeviceSnapshot;
  readonly isDesktop: boolean;
  readonly synthetic: boolean;
}) {
  const { locale, t } = useI18n();
  const [state, setState] = useState<ReadState>({ phase: "idle" });
  const [selected, setSelected] = useState<readonly number[]>([]);
  const [destination, setDestination] = useState<ExportFolder>();
  const [picking, setPicking] = useState(false);
  const [pickerError, setPickerError] = useState<string>();
  const picker = useRef<symbol | undefined>(undefined);
  const checkRequest = useRef<symbol | undefined>(undefined);
  const [checking, setChecking] = useState(false);
  const [liveError, setLiveError] = useState<string>();
  const [checked, setChecked] = useState<{ candidates: readonly number[]; result: LivePhotoCheck }>();
  const [pair, setPair] = useState<LivePhotoPair>();
  const [active, setActive] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [progress, setProgress] = useState<DeviceExportProgress>();
  const [summary, setSummary] = useState<DeviceExportSummary>();
  const [exportError, setExportError] = useState<string>();
  const task = useRef<{ id: string; departed: boolean; acknowledged: boolean } | undefined>(undefined);
  const labels = t.photos;
  const originals = labels.originals;
  const reasons = t.backups.disabledReasons;
  const blocked = !isDesktop ? labels.deviceUnavailable
    : !device ? reasons.noDevice
    : device.connection === "disconnected" ? reasons.disconnected
    : device.trust === "trust_required" ? reasons.trustRequired
    : device.trust === "locked" ? reasons.locked
    : device.trust === "unknown" ? reasons.unknownTrust
    : undefined;

  useEffect(() => () => {
    picker.current = undefined;
    checkRequest.current = undefined;
    if (task.current) {
      task.current.departed = true;
      if (task.current.acknowledged) void cancelDeviceExport(task.current.id).catch(() => {});
    }
  }, []);

  async function read() {
    if (!device || blocked || checkRequest.current) return;
    clearPair();
    setSelected([]);
    setSummary(undefined);
    setExportError(undefined);
    setPickerError(undefined);
    setState({ phase: "reading" });
    try {
      setState({ phase: "ready", index: await listDevicePhotos(device.id) });
    } catch (error) {
      setState({ phase: "failed", error });
    }
  }

  let status = blocked;
  if (!status && state.phase === "reading") status = labels.scanning;
  if (!status && state.phase === "failed") {
    status = state.error === "task_in_progress" ? t.backups.errors.task_in_progress
      : state.error === "device_locked" ? reasons.locked
      : state.error === "device_disconnected" ? reasons.disconnected
      : state.error === "trust_required" ? reasons.trustRequired
      : labels.scanFailed;
  }
  const index = !blocked && state.phase === "ready" ? state.index : undefined;
  if (index && !index.entries.length && !index.limited) status = labels.empty;
  if (index?.limited) status = labels.limited;

  function clearPair() {
    setPair(undefined);
    setChecked(undefined);
    setLiveError(undefined);
  }

  async function checkPair() {
    if (!device || blocked || !index || selected.length < 2 || selected.length > 8 || checkRequest.current) return;
    const token = Symbol();
    checkRequest.current = token;
    clearPair();
    setChecking(true);
    try {
      const result = await checkLivePhotos(device.id, index.scanId, selected);
      if (checkRequest.current === token) setChecked({ candidates: selected, result });
    } catch (error) {
      if (checkRequest.current !== token) return;
      setLiveError(error === "device_disconnected" ? reasons.disconnected
        : error === "device_locked" ? reasons.locked
        : error === "trust_required" ? reasons.trustRequired
        : error === "task_in_progress" ? t.backups.errors.task_in_progress
        : error === "invalid_selection" || error === "source_changed" ? originals.changed
        : error === "pair_timed_out" ? labels.live.timedOut
        : labels.live.failed);
    } finally {
      if (checkRequest.current === token) {
        checkRequest.current = undefined;
        setChecking(false);
      }
    }
  }

  async function chooseFolder() {
    if (!device || blocked || !index || picker.current || task.current || checkRequest.current) return;
    const pending = Symbol();
    picker.current = pending;
    setPicking(true);
    setPickerError(undefined);
    try {
      const chosen = await choosePhotoDestination(device.id, index.scanId, locale === "zh-CN");
      if (picker.current === pending && chosen) {
        setDestination(chosen);
        setSummary(undefined);
        setExportError(undefined);
      }
    } catch (error) {
      if (picker.current === pending) {
        setPickerError(error === "invalid_destination" ? originals.badDestination
          : error === "invalid_selection" ? originals.changed
          : error === "device_disconnected" ? reasons.disconnected
          : error === "device_locked" ? reasons.locked
          : error === "trust_required" ? reasons.trustRequired
          : originals.pickerFailed);
      }
    } finally {
      if (picker.current === pending) {
        picker.current = undefined;
        setPicking(false);
      }
    }
  }

  async function start() {
    if (!device || blocked || !index || !selected.length || task.current || picker.current || checkRequest.current || !destination) return;
    const job = { id: crypto.randomUUID(), departed: false, acknowledged: false };
    task.current = job;
    setActive(true);
    setProgress(undefined);
    setSummary(undefined);
    setExportError(undefined);
    try {
      const exported = await exportDevicePhotos({
        id: job.id, deviceId: device.id, scanId: index.scanId, selected,
        destinationId: destination.id,
        pairSelection: pair && checked ? { pair, candidates: checked.candidates } : undefined,
      }, update => {
        job.acknowledged = true;
        if (job.departed) void cancelDeviceExport(job.id).catch(() => {});
        else if (task.current === job) setProgress(update);
      });
      if (!job.departed) setSummary(exported);
    } catch (error) {
      if (!job.departed) {
        const code = typeof error === "string" ? error : "unavailable";
        setExportError(code);
        if (code === "pair_changed") clearPair();
        if (code === "source_changed" || code === "invalid_selection" || code === "device_disconnected") {
          setSelected([]);
          setState({ phase: "idle" });
        }
      }
    } finally {
      task.current = undefined;
      if (!job.departed) {
        setActive(false);
        setCancelling(false);
      }
    }
  }

  async function cancel() {
    if (!task.current?.acknowledged) return;
    const job = task.current;
    setCancelling(true);
    try {
      await cancelDeviceExport(job.id);
    } catch {
      if (task.current === job && !job.departed) {
        setExportError("cancel_failed");
        setCancelling(false);
      }
    }
  }

  const errorMessage = exportError && ({
    cancelled: labels.cancelled,
    cancel_failed: labels.cancelFailed,
    invalid_destination: originals.badDestination,
    source_changed: originals.changed,
    invalid_selection: originals.changed,
    integrity: originals.integrity,
    pair_changed: labels.live.changed,
    pair_timed_out: labels.live.timedOut,
    cleanup_failed: originals.cleanupFailed,
    device_disconnected: reasons.disconnected,
    trust_required: reasons.trustRequired,
    device_locked: reasons.locked,
    task_in_progress: t.backups.errors.task_in_progress,
  } as Record<string, string>)[exportError];

  return (
    <>
      <header className="page-header">
        <h1 className="page-title">{labels.deviceTitle}</h1>
        <p className="page-sub">{synthetic ? originals.auditSource : labels.deviceBody}</p>
      </header>
      {!blocked && (
        <div className="filter-row">
          <Button variant="quiet" disabled={active || picking || checking || state.phase === "reading"} onClick={() => void read()}>
            {labels.scan}
          </Button>
        </div>
      )}
      <p role="status" className="page-sub">{status}</p>
      {device && index && index.entries.length > 0 && (
        <>
          <DeviceMediaTable key={index.scanId} deviceId={device.id} index={index}
            selected={selected} disabled={active || picking || checking}
            onSelect={(id, isChecked) => {
              clearPair();
              setSelected(prior => isChecked ? [...prior, id] : prior.filter(value => value !== id));
            }} />
          <LivePhotoControls index={index} selectedCount={selected.length} pending={checking}
            result={checked?.result} error={liveError} chosen={pair} disabled={active || picking}
            onCheck={() => void checkPair()} onChoose={chosen => {
              setPair(chosen);
              setSelected([chosen.photo, chosen.video]);
              setExportError(undefined);
              setSummary(undefined);
            }} />
          <section className="media-export-controls" aria-label={originals.name}>
            <div className="media-export-destination">
              <span className="fact-label">{originals.destination}</span>
              <div className="filter-row">
                <Button variant="quiet" aria-describedby="local-media-folder-help" disabled={active || picking || checking}
                  onClick={() => void chooseFolder()}>
                  {destination ? originals.changeFolder : originals.chooseFolder}
                </Button>
                <span role="status" className="page-sub" style={{ overflowWrap: "anywhere" }}>
                  {destination?.displayPath ?? originals.noFolder}
                </span>
              </div>
              <p id="local-media-folder-help" className="page-sub">{originals.destinationHelp}</p>
              {pickerError && <p role="status" className="page-sub">{pickerError}</p>}
            </div>
            <div className="filter-row">
              <Button variant="primary" disabled={active || picking || checking || !selected.length || !destination}
                onClick={() => void start()}>{pair ? labels.live.export : originals.name}</Button>
              <span className="page-sub">{labels.selected(selected.length)}</span>
              {active && <Button variant="quiet" disabled={!progress || cancelling || progress.phase === "publishing"}
                onClick={() => void cancel()}>{labels.cancel}</Button>}
            </div>
          </section>
        </>
      )}
      <div role="status" className="media-export-status">
        {active && (
          <>
            <p className="page-sub">{cancelling ? labels.cancelling : originals[progress?.phase ?? "preparing"]}</p>
            {progress && progress.totalBytes > 0 && (
              <progress aria-label={originals.name} max={progress.totalBytes} value={progress.bytesDone} />
            )}
            {progress && <p className="page-sub tabular">
              {originals.progress(formatBytes(progress.bytesDone), formatBytes(progress.totalBytes))}
            </p>}
          </>
        )}
        {exportError && <p className="page-sub">{errorMessage ?? labels.exportFailed}</p>}
        {summary && (
          <div className="media-export-result">
            <h2>{originals.success(summary.files.length)}</h2>
            <p className="page-sub">{originals.manifest}</p>
            {!synthetic && <p className="page-sub"><code>{summary.folder}</code></p>}
            <ul>{summary.files.map(file => <li key={file.name}>{file.name}</li>)}</ul>
          </div>
        )}
      </div>
    </>
  );
}

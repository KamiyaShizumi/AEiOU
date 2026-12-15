// SPDX-License-Identifier: GPL-3.0-or-later

import { BackupContacts } from "./BackupContacts.tsx";
import { BackupLibrary, VoiceMemos, voiceMemoTitle } from "./BackupLibrary.tsx";
import { BackupCalendar, calendarTitle } from "./BackupCalendar.tsx";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type {
  BackendErrorCode,
  BackupMode,
  BackupTask,
  DeviceSnapshot,
} from "../../../shared/frontend/contract.ts";
import { useBackendActions, useBackendSnapshot } from "../backend/context.tsx";
import { formatBytes, formatRate } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import { ConfirmDialog } from "../ui/Dialog.tsx";
import { EncryptedBackup } from "./EncryptedBackup.tsx";
import { BackupNotes } from "./BackupNotes.tsx";
import { BackupMessages } from "./BackupMessages.tsx";
import { BackupCalls } from "./BackupCalls.tsx";
import { FactList } from "../ui/FactList.tsx";
import { AlertIcon, CheckIcon } from "../ui/Icon.tsx";

const ACTIVE_STATES = new Set(["preparing", "transferring", "committing", "verifying"]);
const STEP_ORDER = ["preparing", "transferring", "committing", "verifying", "completed"] as const;
type Inspection = "verified" | "incomplete" | "missing_files" | "unverifiable" | "encrypted";
interface ManifestListing {
  entries: readonly { domain: string; path: string }[];
  limited: boolean;
}

function OpenBackupFolder() {
  const { t, locale } = useI18n();
  const labels = workflowCopy(locale).manifest;
  const [token, setToken] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [view, setView] = useState<"files" | "voice" | "calendar">("files");
  const [error, setError] = useState<string>();

  useEffect(() => () => {
    if (token) void invoke("close_plain_backup_library", { token }).catch(() => {});
  }, [token]);

  async function open() {
    if (busy || exporting) return;
    setBusy(true);
    setError(undefined);
    try {
      const id = await invoke<string | null>("open_plain_backup_library", { simplifiedChinese: locale === "zh-CN" });
      if (id) { setView("files"); setToken(id); }
    } catch (reason) {
      setError(reason === "encrypted" ? labels.encrypted
        : reason === "busy" ? t.backups.inspection.busy : labels.folderFailed);
    } finally { setBusy(false); }
  }

  return (
    <div className="section-block">
      <Button variant="quiet" disabled={busy || exporting} onClick={() => void open()}>{labels.openFolder}</Button>
      <p className="page-sub">{labels.folderHelp}</p>
      <p className="page-sub" role="status">{busy ? labels.openingFolder : error}</p>
      {token && <>
        <BackupContacts key={token + "contacts"} token={token} encrypted={false} disabled={busy || exporting} onBusyChange={setExporting} />
        <BackupMessages key={token + "messages"} token={token} encrypted={false} disabled={busy || exporting} onBusyChange={setExporting} />
        <BackupCalls key={token + "calls"} token={token} encrypted={false} disabled={busy || exporting} onBusyChange={setExporting} />
        <BackupNotes key={token + "notes"} token={token} disabled={busy || exporting} />
        <div className="filter-row">
          <Button variant="quiet" aria-pressed={view === "voice"} disabled={busy || exporting}
            onClick={() => setView(view === "voice" ? "files" : "voice")}>
            {voiceMemoTitle(locale === "zh-CN")}
          </Button>
          <Button variant="quiet" aria-pressed={view === "calendar"} disabled={busy || exporting}
            onClick={() => setView(view === "calendar" ? "files" : "calendar")}>
            {calendarTitle(locale === "zh-CN")}
          </Button>
        </div>
        {view === "voice" && <VoiceMemos key={token} token={token} encrypted={false} disabled={busy} onBusyChange={setExporting} />}
        {view === "calendar" && <BackupCalendar key={token} token={token} encrypted={false} disabled={busy} onBusyChange={setExporting} />}
        {view === "files" && <BackupLibrary key={token} token={token} tableLabel={labels.openFolder} encrypted={false}
          disabled={busy} onBusyChange={setExporting} />}
      </>}
    </div>
  );
}

function InspectBackup({ id }: { readonly id: string }) {
  const { t, locale } = useI18n();
  const text = t.backups.inspection;
  const manifest = workflowCopy(locale).manifest;
  const [status, setStatus] = useState<Inspection | "busy" | "checking">();
  const [listing, setListing] = useState<
    { phase: "loading" | "failed" | "encrypted" }
    | ({ phase: "ready" } & ManifestListing)
  >();
  const [extracting, setExtracting] = useState(false);
  const [feedback, setFeedback] = useState<string>();

  async function check() {
    setStatus("checking");
    try {
      setStatus(await invoke<Inspection>("inspect_local_backup", { taskId: id }));
    } catch (error) {
      setStatus(error === "task_in_progress" ? "busy" : "unverifiable");
    }
  }

  async function browse() {
    setFeedback(undefined);
    setListing({ phase: "loading" });
    try {
      const result = await invoke<ManifestListing>(
        "browse_backup_manifest", { taskId: id },
      );
      setListing({ phase: "ready", ...result });
    } catch (error) {
      setListing({ phase: error === "backup_encrypted" ? "encrypted" : "failed" });
    }
  }

  async function extract(domain: string, path: string) {
    setExtracting(true);
    setFeedback(undefined);
    try {
      const result = await invoke<{ name: string; sha256: string } | null>("extract_backup_file", {
        taskId: id, domain, path, simplifiedChinese: locale === "zh-CN",
      });
      if (result) setFeedback(manifest.extracted(result.name));
    } catch (error) {
      setFeedback(error === "encrypted" ? manifest.encrypted
        : error === "missing_files" ? manifest.missing
        : error === "exists" ? manifest.exists
        : error === "invalid_destination" ? manifest.destination
        : error === "busy" ? t.backups.errors.task_in_progress : manifest.extractFailed);
    } finally {
      setExtracting(false);
    }
  }

  return (
    <div>
      <Button size="sm" variant="quiet" disabled={status === "checking" || extracting} onClick={() => void check()}>
        {text.action}
      </Button>
      <div role="status" className="page-sub">{status && text[status]}</div>
      <Button size="sm" variant="quiet" disabled={listing?.phase === "loading" || status === "checking" || extracting}
        onClick={() => void browse()}>{manifest.action}</Button>
      {listing && (
        <div role="status" className="page-sub">
          {listing.phase === "loading" ? manifest.loading : listing.phase === "failed" ? manifest.failed
            : listing.phase === "encrypted" ? manifest.encrypted
            : "entries" in listing && (listing.entries.length > 0 ? (
              <>
                {listing.limited && <p>{manifest.limited}</p>}
                <ul aria-label={manifest.action} style={{ maxHeight: "18rem", overflow: "auto", overflowWrap: "anywhere" }}>
                  {listing.entries.map(({ domain, path }, index) => (
                    <li key={index}>
                      <strong>{domain}</strong><br />{path}
                      <div><Button size="sm" variant="quiet" disabled={extracting || status === "checking"}
                        aria-label={`${manifest.extract} ${path}`}
                        onClick={() => void extract(domain, path)}>{manifest.extract}</Button></div>
                    </li>
                  ))}
                </ul>
              </>
            ) : manifest.empty)}
        </div>
      )}
      <p className="page-sub" role="status">{extracting ? manifest.extracting : feedback}</p>
    </div>
  );
}

function formatTimestamp(finishedAt: number | null | undefined): string {
  if (!finishedAt) return "—";
  const date = new Date(finishedAt * 1000);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString();
}

export function BackupsPage({
  device,
  backupDir,
  isDesktop,
  onNotifyError,
  onToast,
}: {
  readonly device?: DeviceSnapshot;
  readonly backupDir: string;
  readonly isDesktop: boolean;
  readonly onNotifyError: (code: BackendErrorCode) => void;
  readonly onToast: (text: string, tone?: "info" | "danger") => void;
}) {
  const { t } = useI18n();
  const snapshot = useBackendSnapshot();
  const { startBackup, cancelBackup } = useBackendActions();
  const [mode, setMode] = useState<BackupMode>("full");
  const [pendingStart, setPendingStart] = useState(false);
  const [cancelTarget, setCancelTarget] = useState<BackupTask | null>(null);

  const activeTasks = snapshot.backups.filter((task) => ACTIVE_STATES.has(task.state));
  const historyTasks = snapshot.backups
    .filter((task) => !ACTIVE_STATES.has(task.state))
    .slice()
    .reverse();

  const deviceHasActive = Boolean(
    device && activeTasks.some((task) => task.deviceId === device.id),
  );

  let disabledReason: string | null = null;
  if (!device) {
    disabledReason = t.backups.disabledReasons.noDevice;
  } else if (device.connection === "disconnected") {
    disabledReason = t.backups.disabledReasons.disconnected;
  } else if (device.trust === "trust_required") {
    disabledReason = t.backups.disabledReasons.trustRequired;
  } else if (device.trust === "locked") {
    disabledReason = t.backups.disabledReasons.locked;
  } else if (device.trust !== "trusted") {
    disabledReason = t.backups.disabledReasons.unknownTrust;
  } else if (deviceHasActive) {
    disabledReason = t.backups.disabledReasons.taskActive;
  } else if (!device.backupModes.includes(mode)) {
    disabledReason = t.backups.disabledReasons.modeUnavailable;
  }

  const handleStart = async () => {
    if (!device || disabledReason || pendingStart) return;
    setPendingStart(true);
    try {
      const result = await startBackup({ deviceId: device.id, mode });
      if (result.ok) {
        onToast(t.backups.startedToast, "info");
      } else {
        onNotifyError(result.error);
      }
    } finally {
      setPendingStart(false);
    }
  };

  const handleConfirmCancel = async () => {
    if (!cancelTarget) return;
    const targetId = cancelTarget.id;
    setCancelTarget(null);
    const result = await cancelBackup(targetId);
    if (result.ok) {
      onToast(t.backups.cancelledToast, "info");
    } else {
      onNotifyError(result.error);
    }
  };

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{t.backups.title}</h1>
        <p className="page-sub">{t.backups.subtitle}</p>
      </header>

      <section aria-label={t.backups.newHeading}>
        <h2 className="section-heading">{t.backups.newHeading}</h2>

        <div className="mode-grid" role="radiogroup" aria-label={t.backups.newHeading}>
          {(["full", "incremental"] as const).map((candidate) => {
            const supported = !device || device.backupModes.includes(candidate);
            const selected = mode === candidate;
            return (
              <button
                key={candidate}
                type="button"
                role="radio"
                aria-checked={selected}
                disabled={Boolean(device && !supported)}
                className={`mode-card${selected ? " is-selected" : ""}`}
                onClick={() => setMode(candidate)}
              >
                <span className="mode-card-title">{t.backups.modes[candidate].title}</span>
                <span className="mode-card-desc">
                  {device && !supported
                    ? t.backups.modeUnsupported
                    : t.backups.modes[candidate].desc}
                </span>
              </button>
            );
          })}
        </div>

        <FactList
          rows={[
            {
              key: "destination",
              label: t.backups.destinationLabel,
              value: backupDir,
            },
          ]}
        />

        <div className="backup-action-row">
          <Button
            variant="primary"
            disabled={Boolean(disabledReason) || pendingStart}
            onClick={() => void handleStart()}
          >
            {mode === "full" ? t.backups.startFull : t.backups.startIncremental}
          </Button>
          {disabledReason && (
            <span className="page-sub" style={{ margin: 0 }}>
              {disabledReason}
            </span>
          )}
        </div>
      </section>

      <section className="section-block" aria-label={t.backups.activeHeading}>
        <h2 className="section-heading">{t.backups.activeHeading}</h2>
        {activeTasks.length === 0 ? (
          <p className="page-sub">{t.backups.noActiveTask}</p>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
            {activeTasks.map((task) => {
              const currentIdx = STEP_ORDER.indexOf(
                task.state as (typeof STEP_ORDER)[number],
              );
              const pct =
                task.totalBytes && task.totalBytes > 0
                  ? Math.min(100, Math.round((task.bytesTransferred / task.totalBytes) * 100))
                  : null;
              const deviceLabel =
                task.deviceModel ??
                snapshot.devices.find((d) => d.id === task.deviceId)?.model ??
                task.deviceId;

              return (
                <div
                  key={task.id}
                  style={{
                    paddingBottom: 18,
                    borderBottom: "1px solid var(--rule)",
                  }}
                >
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "baseline",
                      gap: 12,
                    }}
                  >
                    <strong>
                      {deviceLabel} — {t.backups.modes[task.mode].title}
                    </strong>
                    <span className="pill pill-cobalt">{t.backups.states[task.state]}</span>
                  </div>

                  <div className="stepper" aria-label={t.backups.activeHeading}>
                    {t.backups.steps.map((step, idx) => {
                      const isDone = idx < currentIdx;
                      const isActive = idx === currentIdx;
                      return (
                        <span
                          key={step.key}
                          className={[
                            "step-item",
                            isActive ? "is-active" : "",
                            isDone ? "is-done" : "",
                          ]
                            .filter(Boolean)
                            .join(" ")}
                        >
                          {isDone ? (
                            <CheckIcon size={13} />
                          ) : (
                            <span className="tabular">{idx + 1}.</span>
                          )}
                          <span>{step.label}</span>
                        </span>
                      );
                    })}
                  </div>

                  <div
                    className="progress-track"
                    role="progressbar"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={pct ?? undefined}
                  >
                    <div
                      className={`progress-fill${pct === null ? " is-indeterminate" : ""}`}
                      style={pct !== null ? { width: `${pct}%` } : undefined}
                    />
                  </div>

                  <div
                    style={{
                      display: "flex",
                      flexWrap: "wrap",
                      justifyContent: "space-between",
                      alignItems: "center",
                      gap: 12,
                      marginTop: 10,
                      fontSize: "var(--text-13)",
                    }}
                  >
                    <div className="tabular" style={{ display: "flex", gap: 18, color: "var(--ink-muted)" }}>
                      <span>
                        {t.backups.transferredLabel}: {formatBytes(task.bytesTransferred)}
                        {task.totalBytes !== null
                          ? ` / ${formatBytes(task.totalBytes)} (${pct}%)`
                          : ` (${t.backups.totalUnknown})`}
                      </span>
                      <span>
                        {t.backups.rateLabel}: {formatRate(task.bytesPerSecond)}
                      </span>
                    </div>

                    <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                      {!task.canCancel && (
                        <span style={{ color: "var(--ink-muted)" }}>
                          {t.backups.cannotCancelCommitting}
                        </span>
                      )}
                      <Button
                        size="sm"
                        variant="quiet"
                        disabled={!task.canCancel}
                        onClick={() => setCancelTarget(task)}
                      >
                        {t.backups.cancelTask}
                      </Button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      <section className="section-block" aria-label={t.backups.historyHeading}>
        <h2 className="section-heading">{t.backups.historyHeading}</h2>
        {isDesktop && <>
          <OpenBackupFolder />
          <EncryptedBackup />
        </>}
        {historyTasks.length === 0 ? (
          <p className="page-sub">{t.backups.noHistory}</p>
        ) : (
          <table className="data-table">
            <thead>
              <tr>
                <th>{t.backups.colTime}</th>
                <th>{t.backups.colDevice}</th>
                <th>{t.backups.colMode}</th>
                <th>{t.backups.colSize}</th>
                <th>{t.backups.inspection.recorded}</th>
                {snapshot.source === "native" && <th>{t.backups.inspection.column}</th>}
              </tr>
            </thead>
            <tbody>
              {historyTasks.map((task) => {
                const deviceLabel =
                  task.deviceModel ??
                  snapshot.devices.find((d) => d.id === task.deviceId)?.model ??
                  task.deviceId;
                return (
                  <tr key={task.id}>
                    <td className="tabular">{formatTimestamp(task.finishedAt)}</td>
                    <td>{deviceLabel}</td>
                    <td>{t.backups.modes[task.mode].title}</td>
                    <td className="tabular">{formatBytes(task.bytesTransferred)}</td>
                    <td>
                      <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                        <span
                          className={`pill ${
                            task.state === "completed"
                              ? "pill-aqua"
                              : task.state === "failed"
                                ? "pill-danger"
                                : "pill-warn"
                          }`}
                          style={{ alignSelf: "flex-start" }}
                        >
                          {task.state === "failed" && <AlertIcon size={12} />}
                          {t.backups.states[task.state]}
                        </span>
                        {task.error && (
                          <span style={{ color: "var(--danger)", fontSize: "var(--text-12)" }}>
                            {t.backups.errors[task.error]}
                          </span>
                        )}
                      </div>
                    </td>
                    {snapshot.source === "native" && <td>{task.state === "completed" && <InspectBackup id={task.id} />}</td>}
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </section>

      <ConfirmDialog
        open={Boolean(cancelTarget)}
        title={t.backups.cancelDialogTitle}
        message={t.backups.cancelDialogBody}
        confirmLabel={t.backups.cancelConfirm}
        cancelLabel={t.backups.keepRunning}
        closeLabel={t.app.close}
        onConfirm={() => void handleConfirmCancel()}
        onCancel={() => setCancelTarget(null)}
      />
    </div>
  );
}

// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import type {
  BackendErrorCode,
  BackupMode,
  BackupState,
  BackupTask,
  DeviceSnapshot,
} from "../../../shared/frontend/contract.ts";
import { useBackendActions, useBackendSnapshot } from "../backend/context.tsx";
import { formatBytes, formatRate } from "../backend/format.ts";
import { AlertIcon, BackupIcon, FolderIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ConfirmDialog } from "../components/ui/Dialog.tsx";
import { DirectoryPickerDialog } from "../components/ui/DirectoryPickerDialog.tsx";
import { useI18n } from "../i18n/context.tsx";

const ACTIVE_STATES = new Set<BackupState>(["preparing", "transferring", "committing", "verifying"]);
const PIPELINE_STEPS: readonly BackupState[] = [
  "preparing",
  "transferring",
  "committing",
  "verifying",
  "completed",
];

function stateBadgeClass(state: BackupState): string {
  switch (state) {
    case "completed":
      return "badge badge-ok";
    case "failed":
      return "badge badge-danger";
    case "cancelled":
      return "badge badge-warn";
    default:
      return "badge badge-aqua";
  }
}

export function BackupsView({
  device,
  backupDir,
  onChangeBackupDir,
}: {
  readonly device?: DeviceSnapshot;
  readonly backupDir: string;
  readonly onChangeBackupDir?: (path: string) => void;
}) {
  const snapshot = useBackendSnapshot();
  const { startBackup, cancelBackup } = useBackendActions();
  const { t, locale } = useI18n();
  const [errorCode, setErrorCode] = useState<BackendErrorCode | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [cancelTarget, setCancelTarget] = useState<BackupTask | null>(null);

  const hasActiveOnDevice = snapshot.backups.some((task) =>
    (snapshot.source === "native" || task.deviceId === device?.id) && ACTIVE_STATES.has(task.state));

  const canFull = Boolean(device && device.backupModes.includes("full") && !hasActiveOnDevice);
  const canIncremental = Boolean(
    device && device.backupModes.includes("incremental") && !hasActiveOnDevice,
  );

  const disabledReason = !device
    ? t.device.disabledReason.noDevice
    : device.connection === "disconnected"
      ? t.device.disabledReason.disconnected
      : device.trust === "locked"
        ? t.backups.errors.device_locked
        : device.trust !== "trusted"
        ? t.device.disabledReason.trustRequired
        : hasActiveOnDevice
          ? t.device.disabledReason.taskInProgress
          : device.backupModes.length === 0 ? t.backups.errors.operation_unavailable
            : snapshot.source === "native" && !canIncremental ? t.backups.errors.backup_base_missing : null;

  const handleStart = async (mode: BackupMode) => {
    if (!device) return;
    setErrorCode(null);
    const result = await startBackup({ deviceId: device.id, mode });
    if (!result.ok) {
      setErrorCode(result.error);
    }
  };

  const handleConfirmCancel = async () => {
    if (!cancelTarget) return;
    const taskId = cancelTarget.id;
    setCancelTarget(null);
    const result = await cancelBackup(taskId);
    if (!result.ok) {
      setErrorCode(result.error);
    }
  };

  const sortedTasks = [...snapshot.backups]
    .reverse()
    .sort((a, b) => Number(ACTIVE_STATES.has(b.state)) - Number(ACTIVE_STATES.has(a.state)));

  return (
    <div className="stage-inner">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t.backups.title}</h1>
          <p className="page-subtitle">{t.backups.subtitle}</p>
        </div>
      </div>

      {errorCode && (
        <div className="banner banner-danger" role="alert" style={{ justifyContent: "space-between" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <AlertIcon size={18} style={{ color: "var(--status-danger)", flexShrink: 0 }} />
            <div>
              <div style={{ fontWeight: 600 }}>{t.backups.errors[errorCode]}</div>
              <div className="mono" style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>
                {errorCode}
              </div>
            </div>
          </div>
          <Button variant="subtle" size="sm" onClick={() => setErrorCode(null)}>
            {t.backups.dismissError}
          </Button>
        </div>
      )}

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.backups.commandDeckTitle}</h2>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button variant="primary" disabled={!canFull} onClick={() => handleStart("full")}>
              <BackupIcon size={15} />
              {t.backups.fullBackup}
            </Button>
            <Button
              variant="secondary"
              disabled={!canIncremental}
              onClick={() => handleStart("incremental")}
            >
              {t.backups.incrementalBackup}
            </Button>
          </div>
        </div>

        <div className="settings-rows">
          <div className="settings-row">
            <div>
              <div style={{ fontSize: 12.5, color: "var(--ink-muted)" }}>
                {t.backups.targetDirectoryLabel}
              </div>
              <div className="mono" style={{ fontSize: 13.5, fontWeight: 600, marginTop: 2 }}>
                {backupDir}
              </div>
            </div>
            {onChangeBackupDir && <Button variant="secondary" onClick={() => setPickerOpen(true)}>
              <FolderIcon size={15} />
              {t.backups.chooseDirectory}
            </Button>}
          </div>
          {disabledReason && (
            <div className="settings-row">
              <span className="action-hint">{disabledReason}</span>
            </div>
          )}
        </div>
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.backups.activeAndHistoryTitle}</h2>
        </div>

        {sortedTasks.length === 0 ? (
          <p style={{ margin: 0, color: "var(--ink-muted)", fontSize: 13 }}>{t.backups.noTasks}</p>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
            {sortedTasks.map((task) => {
              const isActiveTask = ACTIVE_STATES.has(task.state);
              const stepIdx = PIPELINE_STEPS.indexOf(task.state);
              const isIndeterminate = task.totalBytes === null && isActiveTask;
              const percent =
                task.totalBytes !== null && task.totalBytes > 0
                  ? Math.min(100, Math.round((task.bytesTransferred / task.totalBytes) * 100))
                  : null;

              return (
                <article
                  key={task.id}
                  className={["task-card", isActiveTask ? "is-active" : ""].filter(Boolean).join(" ")}
                >
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 10,
                      flexWrap: "wrap",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                      <span className="mono" style={{ fontWeight: 650 }}>
                        {task.id}
                      </span>
                      <span className="badge badge-aqua">{t.backups.modeLabels[task.mode]}</span>
                      <span className={stateBadgeClass(task.state)}>
                        {t.backups.stateLabels[task.state]}
                      </span>
                      <span style={{ fontSize: 12.5, color: "var(--ink-muted)" }}>
                        {t.backups.taskDevice}: <span className="mono">{task.deviceModel ?? (task.deviceId || t.device.unknownModel)}</span>
                      </span>
                      {task.finishedAt && <time dateTime={new Date(task.finishedAt).toISOString()}>
                        {new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "short" }).format(task.finishedAt)}
                      </time>}
                    </div>

                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      {!task.canCancel && isActiveTask && (
                        <span style={{ fontSize: 12, color: "var(--ink-muted)" }}>
                          {task.cancelRequested ? t.backups.cancelling : t.backups.cancelLockedHint}
                        </span>
                      )}
                      {isActiveTask && (
                        <Button
                          variant="danger"
                          size="sm"
                          disabled={!task.canCancel}
                          onClick={() => setCancelTarget(task)}
                        >
                          {t.backups.cancelAction}
                        </Button>
                      )}
                    </div>
                  </div>

                  <div className="stepper" aria-label={t.backups.pipelineTitle}>
                    {PIPELINE_STEPS.map((step, idx) => {
                      const isDone =
                        task.state === "completed" || (stepIdx !== -1 && idx < stepIdx);
                      const isStepActive = task.state === step && task.state !== "completed";
                      return (
                        <div
                          key={step}
                          className={[
                            "stepper-item",
                            isDone ? "is-done" : "",
                            isStepActive ? "is-active" : "",
                          ]
                            .filter(Boolean)
                            .join(" ")}
                        >
                          <div className="stepper-track" />
                          <span className="stepper-label">{t.backups.stateLabels[step]}</span>
                        </div>
                      );
                    })}
                  </div>

                  <div className="progress-track" aria-label={t.backups.bytesTransferred}>
                    {isIndeterminate ? (
                      <div className="progress-indeterminate" />
                    ) : (
                      <div
                        className="progress-fill"
                        style={{
                          width: `${
                            percent !== null ? percent : task.state === "completed" ? 100 : 0
                          }%`,
                        }}
                      />
                    )}
                  </div>

                  <div className="task-footer-grid tabular">
                    <div>
                      {t.backups.bytesTransferred}: {formatBytes(task.bytesTransferred)}
                      {task.totalBytes !== null
                        ? ` / ${formatBytes(task.totalBytes)} (${percent}%)`
                        : ` (${t.backups.totalUnknown})`}
                    </div>
                    <div>
                      {t.backups.transferRate}: {formatRate(task.bytesPerSecond)}
                    </div>
                    <div>
                      {t.backups.statusLabel}: {t.backups.stateLabels[task.state]}
                    </div>
                  </div>

                  {task.error && (
                    <div className="banner banner-danger" style={{ padding: "8px 12px", fontSize: 12.5 }}>
                      {t.backups.errors[task.error]} ({task.error})
                    </div>
                  )}
                </article>
              );
            })}
          </div>
        )}
      </section>

      {onChangeBackupDir && <DirectoryPickerDialog
        open={pickerOpen}
        initialPath={backupDir}
        onSelect={onChangeBackupDir}
        onClose={() => setPickerOpen(false)}
      />}

      <ConfirmDialog
        open={cancelTarget !== null}
        title={t.backups.cancelConfirmTitle}
        message={t.backups.cancelConfirmBody}
        confirmLabel={t.backups.cancelConfirmAction}
        cancelLabel={t.backups.keepRunningAction}
        danger
        onConfirm={handleConfirmCancel}
        onCancel={() => setCancelTarget(null)}
      />
    </div>
  );
}

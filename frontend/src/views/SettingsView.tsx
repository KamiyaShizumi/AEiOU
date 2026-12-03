// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import type { DesktopState } from "../backend/desktop.ts";
import { FolderIcon, ShieldIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { ConfirmDialog } from "../components/ui/Dialog.tsx";
import { DirectoryPickerDialog } from "../components/ui/DirectoryPickerDialog.tsx";
import { SegmentedControl } from "../components/ui/SegmentedControl.tsx";
import { useI18n } from "../i18n/context.tsx";
import type { Locale } from "../i18n/messages.ts";
import { useTheme, type ThemePreference } from "../theme/context.tsx";

export function SettingsView({
  desktop,
  backupDir,
  onChangeBackupDir,
  onToast,
}: {
  readonly desktop?: DesktopState;
  readonly backupDir: string;
  readonly onChangeBackupDir: (path: string) => void;
  readonly onToast: (text: string) => void;
}) {
  const { locale, setLocale, t } = useI18n();
  const { theme, setTheme } = useTheme();
  const [pickerOpen, setPickerOpen] = useState(false);
  const [cleanOpen, setCleanOpen] = useState(false);
  const [cacheCleaned, setCacheCleaned] = useState(false);

  return (
    <div className="stage-inner">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t.settings.title}</h1>
          <p className="page-subtitle">{t.settings.subtitle}</p>
        </div>
      </div>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.settings.appearanceTitle}</h2>
        </div>

        <div className="settings-rows">
          <div className="settings-row">
            <div>
              <div style={{ fontWeight: 600 }}>{t.settings.languageLabel}</div>
              <div style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
                {t.settings.languageDesc}
              </div>
            </div>
            <SegmentedControl<Locale>
              ariaLabel={t.settings.languageLabel}
              value={locale}
              options={[
                { value: "zh-CN", label: "简体中文" },
                { value: "en", label: "English" },
              ]}
              onChange={setLocale}
            />
          </div>

          <div className="settings-row">
            <div>
              <div style={{ fontWeight: 600 }}>{t.settings.themeLabel}</div>
              <div style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
                {t.settings.themeDesc}
              </div>
            </div>
            <SegmentedControl<ThemePreference>
              ariaLabel={t.settings.themeLabel}
              value={theme}
              options={[
                { value: "light", label: t.settings.themes.light },
                { value: "dark", label: t.settings.themes.dark },
                { value: "system", label: t.settings.themes.system },
              ]}
              onChange={setTheme}
            />
          </div>
        </div>
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title" style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <ShieldIcon size={16} />
            {t.settings.privacyTitle}
          </h2>
          <span className="badge badge-ok">{t.app.offlineBadge}</span>
        </div>
        <p style={{ margin: 0, color: "var(--ink-secondary)", fontSize: 13, lineHeight: 1.6 }}>
          {t.settings.privacyDesc}
        </p>
      </section>

      {desktop ? (
        <section className="panel">
          <div className="panel-header">
            <h2 className="panel-title">{t.settings.dataRootLabel}</h2>
          </div>
          <p className="mono" style={{ overflowWrap: "anywhere" }}>
            {desktop.phase === "ready" ? desktop.info.dataDir : t.desktop.status[desktop.phase]}
          </p>
          {desktop.phase === "ready" && (
            <dl>
              <dt>{t.settings.backupDirLabel}</dt>
              <dd className="mono" style={{ overflowWrap: "anywhere" }}>{desktop.info.backupDir}</dd>
              <dt>{t.desktop.serviceLabel}</dt>
              <dd>{t.desktop.appleService[desktop.info.appleService]}</dd>
            </dl>
          )}
        </section>
      ) : <>
      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.settings.storageTitle}</h2>
        </div>
        <p style={{ margin: "0 0 14px", color: "var(--ink-secondary)", fontSize: 13, lineHeight: 1.55 }}>
          {t.settings.storageDesc}
        </p>

        <div className="storage-bar" aria-hidden="true">
          <div className="storage-bar-protected" />
          <div
            className="storage-bar-cleanable"
            style={{ width: cacheCleaned ? "0%" : "14%" }}
          />
        </div>
        <div className="storage-legend">
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <span style={{ width: 9, height: 9, borderRadius: 2, background: "var(--accent-cobalt)" }} />
            {t.settings.storageBarProtected}
          </span>
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <span style={{ width: 9, height: 9, borderRadius: 2, background: "var(--accent-aqua)" }} />
            {t.settings.storageBarCleanable}: {cacheCleaned ? "0.0 MB" : "12.4 MB"}
          </span>
        </div>

        <div className="settings-rows" style={{ marginBottom: 14 }}>
          <div className="settings-row">
            <div>
              <div style={{ fontWeight: 600 }}>{t.settings.dataRootLabel}</div>
              <div className="mono" style={{ fontSize: 13, color: "var(--ink-secondary)" }}>
                AEiOU/data
              </div>
            </div>
          </div>

          <div className="settings-row">
            <div style={{ minWidth: 0, flex: 1 }}>
              <div style={{ fontWeight: 600 }}>{t.settings.backupDirLabel}</div>
              <div className="mono" style={{ fontSize: 13, color: "var(--ink-secondary)", wordBreak: "break-all" }}>
                {backupDir}
              </div>
            </div>
            <Button size="sm" onClick={() => setPickerOpen(true)}>
              <FolderIcon size={14} />
              {t.settings.changeBackupDir}
            </Button>
          </div>

          <div className="settings-row">
            <div>
              <div style={{ fontWeight: 600 }}>{t.settings.cleanableCacheLabel}</div>
              <div style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
                {cacheCleaned ? "0.0 MB" : t.settings.cleanableCacheItems}
              </div>
            </div>
            <span className="badge badge-aqua tabular">{cacheCleaned ? "0.0 MB" : "12.4 MB"}</span>
          </div>

          <div className="settings-row">
            <div>
              <div style={{ fontWeight: 600 }}>{t.settings.protectedBackupsLabel}</div>
              <div style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
                {t.settings.protectedBackupsValue}
              </div>
            </div>
            <span className="badge badge-ok">{t.settings.storageBarProtected}</span>
          </div>
        </div>

        <div
          className="banner banner-info"
          style={{ justifyContent: "space-between", alignItems: "center", gap: 14 }}
        >
          <span style={{ fontSize: 12.5, flex: 1 }}>{t.settings.protectedBackupsNote}</span>
          <Button
            variant="secondary"
            style={{ flexShrink: 0 }}
            disabled={cacheCleaned}
            onClick={() => setCleanOpen(true)}
          >
            {t.settings.cleanCacheBtn}
          </Button>
        </div>
      </section>

      <DirectoryPickerDialog
        open={pickerOpen}
        initialPath={backupDir}
        onSelect={onChangeBackupDir}
        onClose={() => setPickerOpen(false)}
      />

      <ConfirmDialog
        open={cleanOpen}
        title={t.settings.cleanCacheConfirmTitle}
        message={t.settings.cleanCacheConfirmBody}
        confirmLabel={t.settings.cleanCacheConfirmAction}
        cancelLabel={t.common.cancel}
        onConfirm={() => {
          setCleanOpen(false);
          setCacheCleaned(true);
          onToast(t.settings.cacheCleanedToast);
        }}
        onCancel={() => setCleanOpen(false)}
      />
      </>}
    </div>
  );
}

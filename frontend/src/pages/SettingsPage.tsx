// SPDX-License-Identifier: GPL-3.0-or-later

import type { DesktopState } from "../backend/desktop.ts";
import { writeClipboard } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import type { Locale } from "../i18n/messages.ts";
import { useTheme, type ThemePreference } from "../theme/context.tsx";
import { Button } from "../ui/Button.tsx";
import { FactList, type FactRow } from "../ui/FactList.tsx";
import { CopyIcon } from "../ui/Icon.tsx";
import { Segmented } from "../ui/Segmented.tsx";

export function SettingsPage({
  desktop,
  onToast,
}: {
  readonly desktop?: DesktopState;
  readonly onToast: (text: string, tone?: "info" | "danger") => void;
}) {
  const { locale, setLocale, t } = useI18n();
  const { theme, setTheme } = useTheme();

  const copyPath = async (value: string) => {
    const ok = await writeClipboard(value);
    onToast(ok ? t.settings.copiedPath : t.app.copyFailed, ok ? "info" : "danger");
  };

  const locationRows: FactRow[] =
    desktop?.phase === "ready"
      ? [
          {
            key: "dataDir",
            label: t.settings.dataDirLabel,
            value: (
              <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
                <span>{desktop.info.dataDir}</span>
                <Button size="sm" variant="ghost" onClick={() => void copyPath(desktop.info.dataDir)}>
                  <CopyIcon size={14} />
                  {t.settings.copyPath}
                </Button>
              </span>
            ),
          },
          {
            key: "backupDir",
            label: t.settings.backupDirLabel,
            value: (
              <span style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
                <span>{desktop.info.backupDir}</span>
                <Button size="sm" variant="ghost" onClick={() => void copyPath(desktop.info.backupDir)}>
                  <CopyIcon size={14} />
                  {t.settings.copyPath}
                </Button>
              </span>
            ),
          },
        ]
      : [];

  return (
    <div>
      <header className="page-header">
        <h1 className="page-title">{t.settings.title}</h1>
        <p className="page-sub">{t.settings.subtitle}</p>
      </header>

      <FactList
        rows={[
          {
            key: "language",
            label: t.settings.languageLabel,
            value: (
              <Segmented<Locale>
                ariaLabel={t.settings.languageLabel}
                value={locale}
                options={[
                  { value: "zh-CN", label: "中文" },
                  { value: "en", label: "English" },
                ]}
                onChange={setLocale}
              />
            ),
          },
          {
            key: "theme",
            label: t.settings.themeLabel,
            value: (
              <Segmented<ThemePreference>
                ariaLabel={t.settings.themeLabel}
                value={theme}
                options={[
                  { value: "light", label: t.settings.themes.light },
                  { value: "dark", label: t.settings.themes.dark },
                  { value: "system", label: t.settings.themes.system },
                ]}
                onChange={setTheme}
              />
            ),
          },
        ]}
      />

      <section className="section-block" aria-label={t.settings.locationsHeading}>
        <h2 className="section-heading">{t.settings.locationsHeading}</h2>
        {desktop?.phase === "ready" ? (
          <FactList rows={locationRows} />
        ) : (
          <p className="page-sub">
            {desktop ? t.desktop.status[desktop.phase] : t.settings.browserLocationNote}
          </p>
        )}
      </section>

      {desktop?.phase === "ready" && (
        <section className="section-block" aria-label={t.settings.serviceHeading}>
          <h2 className="section-heading">{t.settings.serviceHeading}</h2>
          <FactList
            rows={[
              {
                key: "appleService",
                label: t.settings.appleServiceLabel,
                value: t.desktop.appleService[desktop.info.appleService],
              },
            ]}
          />
        </section>
      )}

      <section className="section-block" aria-label={t.settings.cacheHeading}>
        <h2 className="section-heading">{t.settings.cacheHeading}</h2>
        <p className="page-sub">{t.settings.cacheNote}</p>
      </section>

      <section className="section-block" aria-label={t.settings.privacyHeading}>
        <h2 className="section-heading">{t.settings.privacyHeading}</h2>
        <p className="page-sub">{t.settings.privacyNote}</p>
      </section>
    </div>
  );
}

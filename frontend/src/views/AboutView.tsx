// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import aeiouIconUrl from "../../../art/icons/AEiOU.png";
import gplLicenseText from "../../../LICENSE?raw";
import { useBackendSnapshot } from "../backend/context.tsx";
import { openDeveloperProfile, type DesktopState } from "../backend/desktop.ts";
import { buildSanitizedDiagnosticsPayload, writeClipboard } from "../backend/format.ts";
import { CopyIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Dialog } from "../components/ui/Dialog.tsx";
import { useI18n } from "../i18n/context.tsx";

export function AboutView({ onToast, desktop }: {
  readonly onToast: (text: string, tone?: "info" | "danger") => void;
  readonly desktop?: DesktopState;
}) {
  const snapshot = useBackendSnapshot();
  const { t } = useI18n();
  const [licenseOpen, setLicenseOpen] = useState(false);

  const info = __AEIOU_BUILD_INFO__;
  const versionDisplay = `${info.version} (${info.utcIsoWeek})`;

  const handleCopyDiagnostics = async () => {
    const copied = await writeClipboard(buildSanitizedDiagnosticsPayload(snapshot));
    onToast(copied ? t.about.copiedDiagnostics : t.app.copyFailed, copied ? "info" : "danger");
  };

  return (
    <div className="stage-inner">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t.about.title}</h1>
          <p className="page-subtitle">{t.about.subtitle}</p>
        </div>
        <Button variant="secondary" onClick={handleCopyDiagnostics}>
          <CopyIcon size={15} />
          {t.about.copyDiagnostics}
        </Button>
      </div>

      <section className="panel">
        <div className="about-hero">
          <img src={aeiouIconUrl} alt={t.about.iconAlt} className="about-icon" />
          <div style={{ flex: 1, minWidth: 220 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
              <h2 style={{ margin: 0, fontSize: 22, fontWeight: 750 }}>AEiOU</h2>
              <span className="badge badge-aqua mono tabular">{versionDisplay}</span>
            </div>
            <p style={{ margin: "6px 0 12px", color: "var(--ink-secondary)", lineHeight: 1.55 }}>
              {t.app.tagline}
            </p>
            <div style={{ display: "flex", alignItems: "center", gap: 18, flexWrap: "wrap", fontSize: 13 }}>
              <span>
                {t.about.developerLabel}:{" "}
                <a
                  href="https://github.com/KamiyaShizumi"
                  target="_blank"
                  rel="noopener noreferrer"
                  onClick={desktop ? event => {
                    event.preventDefault();
                    void openDeveloperProfile().catch(() => onToast(t.desktop.openLinkFailed, "danger"));
                  } : undefined}
                >
                  KamiyaShizumi
                </a>
              </span>
              <span>
                {t.about.licenseLabel}: <span className="mono">GPL-3.0-or-later</span>
              </span>
              <Button size="sm" onClick={() => setLicenseOpen(true)}>
                {t.about.viewLicense}
              </Button>
            </div>
          </div>
        </div>
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.about.buildInfoTitle}</h2>
        </div>
        <div className="spec-list">
          <div className="spec-item">
            <span className="spec-label">{t.about.buildFields.version}</span>
            <span className="spec-value mono tabular">{info.version}</span>
          </div>
          <div className="spec-item">
            <span className="spec-label">{t.about.buildFields.isoWeek}</span>
            <span className="spec-value mono tabular">{info.utcIsoWeek}</span>
          </div>
          <div className="spec-item">
            <span className="spec-label">{t.about.buildFields.builtAtUtc}</span>
            <span className="spec-value mono tabular">{info.builtAtUtc}</span>
          </div>
          <div className="spec-item">
            <span className="spec-label">{t.about.buildFields.gitCommit}</span>
            <span className="spec-value mono">{info.gitCommit}</span>
          </div>
          <div className="spec-item">
            <span className="spec-label">{t.about.buildFields.contractVersion}</span>
            <span className="spec-value mono">{snapshot.contractVersion}</span>
          </div>
          <div className="spec-item">
            <span className="spec-label">{t.about.buildFields.backendSource}</span>
            <span className="spec-value">
              {snapshot.source === "simulated" ? t.app.sourceSimulated : t.app.sourceNative}
            </span>
          </div>
          {desktop?.phase === "ready" && (
            <div className="spec-item">
              <span className="spec-label">WebView2 Runtime</span>
              <span className="spec-value mono">{desktop.info.webviewVersion ?? "—"}</span>
            </div>
          )}
          <div className="spec-item" style={{ gridColumn: "1 / -1" }}>
            <span className="spec-label">{t.about.buildFields.buildTarget}</span>
            <span className="spec-value">{info.buildTarget}</span>
          </div>
        </div>
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2 className="panel-title">{t.about.dependenciesTitle}</h2>
        </div>
        <div className="data-table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>{t.about.depName}</th>
                <th>{t.about.depVersion}</th>
                <th>{t.about.depLicense}</th>
              </tr>
            </thead>
            <tbody>
              {info.dependencies.map((dep) => (
                <tr key={dep.name}>
                  <td className="mono">{dep.name}</td>
                  <td className="mono tabular">{dep.version}</td>
                  <td className="mono">{dep.license}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      <Dialog
        open={licenseOpen}
        title={t.about.licenseModalTitle}
        size="lg"
        onClose={() => setLicenseOpen(false)}
        closeLabel={t.about.close}
        footer={
          <Button variant="primary" onClick={() => setLicenseOpen(false)}>
            {t.about.close}
          </Button>
        }
      >
        <pre className="license-pre">{gplLicenseText}</pre>
      </Dialog>
    </div>
  );
}

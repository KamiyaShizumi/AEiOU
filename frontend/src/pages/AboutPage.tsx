// SPDX-License-Identifier: GPL-3.0-or-later

import { useState } from "react";
import aeiouIconUrl from "../../../art/icons/AEiOU.png";
import projectCopyright from "../../../COPYRIGHT?raw";
import gplLicenseText from "../../../LICENSE?raw";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { useBackendSnapshot } from "../backend/context.tsx";
import { openDeveloperProfile, type DesktopState } from "../backend/desktop.ts";
import { buildSanitizedDiagnosticsPayload, writeClipboard } from "../backend/format.ts";
import type { DeviceDetailsState } from "../hooks/useDeviceDetails.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { Dialog } from "../ui/Dialog.tsx";
import { FactList } from "../ui/FactList.tsx";
import { CopyIcon, LinkIcon } from "../ui/Icon.tsx";

const DEVELOPER_URL = "https://github.com/KamiyaShizumi";

export function AboutPage({
  desktop,
  selectedDevice,
  detailsState,
  onToast,
}: {
  readonly desktop?: DesktopState;
  readonly selectedDevice?: DeviceSnapshot;
  readonly detailsState: DeviceDetailsState;
  readonly onToast: (text: string, tone?: "info" | "danger") => void;
}) {
  const { t } = useI18n();
  const snapshot = useBackendSnapshot();
  const [licenseOpen, setLicenseOpen] = useState(false);

  const info = __AEIOU_BUILD_INFO__;
  const isDesktop = Boolean(desktop);
  const webviewVersion =
    desktop?.phase === "ready" ? desktop.info.webviewVersion ?? "—" : "—";

  const handleCopyDiagnostics = async () => {
    const details = detailsState.phase === "ready" ? detailsState.details : undefined;
    const payload = buildSanitizedDiagnosticsPayload(snapshot, selectedDevice, details);
    const ok = await writeClipboard(payload);
    onToast(ok ? t.about.copiedDiagnostics : t.app.copyFailed, ok ? "info" : "danger");
  };

  return (
    <div>
      <header className="page-header">
        <div className="about-hero">
          <img src={aeiouIconUrl} alt="" className="about-icon" />
          <div>
            <h1 className="page-title">{t.about.title}</h1>
            <p className="page-sub">{t.about.purpose}</p>
          </div>
        </div>
      </header>

      <FactList
        rows={[
          {
            key: "version",
            label: t.about.versionLabel,
            value: `${info.version} (${info.utcIsoWeek})`,
          },
          {
            key: "developer",
            label: t.about.developerLabel,
            value: (
              <a
                href={DEVELOPER_URL}
                target={isDesktop ? undefined : "_blank"}
                rel={isDesktop ? undefined : "noreferrer"}
                style={{ display: "inline-flex", alignItems: "center", gap: 5 }}
                onClick={(event) => {
                  if (!isDesktop) return;
                  event.preventDefault();
                  void openDeveloperProfile().catch(() =>
                    onToast(t.desktop.openLinkFailed, "danger"),
                  );
                }}
              >
                <span>KamiyaShizumi</span>
                <LinkIcon size={13} />
              </a>
            ),
          },
          {
            key: "license",
            label: t.about.licenseLabel,
            value: (
              <span style={{ display: "inline-flex", alignItems: "center", gap: 10 }}>
                <span>GPL-3.0-or-later</span>
                <Button size="sm" variant="quiet" onClick={() => setLicenseOpen(true)}>
                  {t.about.viewLicense}
                </Button>
              </span>
            ),
          },
          {
            key: "copyright",
            label: "Copyright",
            value: projectCopyright.trim(),
          },
        ]}
      />

      <section className="section-block" aria-label={t.about.buildHeading}>
        <h2 className="section-heading">{t.about.buildHeading}</h2>
        <FactList
          rows={[
            { key: "builtAt", label: t.about.builtAtLabel, value: info.builtAtUtc },
            { key: "commit", label: t.about.commitLabel, value: info.gitCommit },
            { key: "target", label: t.about.targetLabel, value: info.buildTarget },
            { key: "contract", label: t.about.contractLabel, value: info.contractVersion },
            {
              key: "source",
              label: t.about.sourceLabel,
              value:
                snapshot.source === "simulated" ? t.app.simulatedBadge : t.app.nativeBadge,
            },
            ...(isDesktop
              ? [{ key: "webview", label: t.about.webviewLabel, value: webviewVersion }]
              : []),
          ]}
        />
        <div style={{ marginTop: 16 }}>
          <Button size="sm" variant="quiet" onClick={() => void handleCopyDiagnostics()}>
            <CopyIcon size={14} />
            {t.about.copyDiagnostics}
          </Button>
        </div>
      </section>

      <section className="section-block" aria-label={t.about.dependenciesHeading}>
        <h2 className="section-heading">{t.about.dependenciesHeading}</h2>
        <table className="data-table">
          <thead>
            <tr>
              <th>{t.about.colDepName}</th>
              <th>{t.about.colDepVersion}</th>
              <th>{t.about.colDepLicense}</th>
            </tr>
          </thead>
          <tbody>
            {info.dependencies.map((dep) => (
              <tr key={dep.name}>
                <td>{dep.name}</td>
                <td className="tabular">{dep.version}</td>
                <td>{dep.license}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>

      <Dialog
        open={licenseOpen}
        wide
        title={t.about.licenseModalTitle}
        closeLabel={t.app.close}
        onClose={() => setLicenseOpen(false)}
      >
        <pre className="license-pre">{gplLicenseText}</pre>
      </Dialog>
    </div>
  );
}

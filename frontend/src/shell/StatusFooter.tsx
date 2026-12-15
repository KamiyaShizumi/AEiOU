// SPDX-License-Identifier: GPL-3.0-or-later

import type { DesktopState } from "../backend/desktop.ts";
import { useI18n } from "../i18n/context.tsx";

export function StatusFooter({
  desktop,
  contractVersion,
  connectedCount,
  activeTaskCount,
}: {
  readonly desktop?: DesktopState;
  readonly contractVersion: string;
  readonly connectedCount: number;
  readonly activeTaskCount: number;
}) {
  const { t } = useI18n();
  const serviceText =
    desktop?.phase === "ready"
      ? `${t.footer.servicePrefix}: ${t.desktop.appleService[desktop.info.appleService]}`
      : desktop
        ? t.desktop.status[desktop.phase]
        : `${t.footer.contractPrefix} ${contractVersion}`;

  return (
    <footer className="shell-foot">
      <div className="foot-group">
        <span role="status">{serviceText}</span>
        <span className="foot-sep" aria-hidden="true" />
        <span className="tabular">{t.footer.connectedDevices(connectedCount)}</span>
        <span className="foot-sep" aria-hidden="true" />
        <span className="tabular">{t.footer.activeTasks(activeTaskCount)}</span>
      </div>
      <div className="foot-group">
        <span className="tabular">
          {__AEIOU_BUILD_INFO__.version} ({__AEIOU_BUILD_INFO__.utcIsoWeek})
        </span>
      </div>
    </footer>
  );
}

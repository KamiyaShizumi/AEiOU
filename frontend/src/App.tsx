// SPDX-License-Identifier: GPL-3.0-or-later

import type { AeiouBackend } from "../../shared/frontend/contract.ts";
import { BackendProvider, type SimulationController } from "./backend/context.tsx";
import { I18nProvider } from "./i18n/context.tsx";
import type { Locale } from "./i18n/messages.ts";
import { Shell, type DesktopShellProps } from "./shell/Shell.tsx";
import { ThemeProvider, type ThemePreference } from "./theme/context.tsx";

export function App({
  backend,
  simulation,
  desktop,
  onRefreshDevices,
  refreshingDevices,
  initialLocale,
  initialTheme,
}: {
  readonly backend: AeiouBackend;
  readonly simulation?: SimulationController;
  readonly initialLocale?: Locale;
  readonly initialTheme?: ThemePreference;
} & DesktopShellProps) {
  return (
    <ThemeProvider initialTheme={initialTheme}>
      <I18nProvider initialLocale={initialLocale}>
        <BackendProvider backend={backend} simulation={simulation}>
          <Shell
            desktop={desktop}
            onRefreshDevices={onRefreshDevices}
            refreshingDevices={refreshingDevices}
          />
        </BackendProvider>
      </I18nProvider>
    </ThemeProvider>
  );
}

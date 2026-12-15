// SPDX-License-Identifier: GPL-3.0-or-later

import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import type { MockScenario } from "../../../shared/frontend/mock.ts";
import type { SimulationController } from "../backend/context.tsx";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { Listbox } from "../ui/Listbox.tsx";
import { Segmented } from "../ui/Segmented.tsx";

export function SimulationBar({
  simulation,
  selectedDevice,
}: {
  readonly simulation: SimulationController;
  readonly selectedDevice?: DeviceSnapshot;
}) {
  const { t } = useI18n();
  const isConnected = selectedDevice?.connection === "connected";

  return (
    <div className="sim-bar" role="region" aria-label={t.simulation.badge}>
      <span className="sim-tag">{t.simulation.badge}</span>

      <div className="sim-group">
        <span className="sim-label">{t.simulation.scenarioLabel}</span>
        <Listbox<MockScenario>
          ariaLabel={t.simulation.scenarioLabel}
          value={simulation.scenario}
          options={[
            { value: "ready", label: t.simulation.scenarios.ready },
            { value: "empty", label: t.simulation.scenarios.empty },
            { value: "trust_required", label: t.simulation.scenarios.trust_required },
            { value: "disconnected", label: t.simulation.scenarios.disconnected },
          ]}
          onChange={simulation.setScenario}
        />
      </div>

      <div className="sim-group">
        <span className="sim-label">{t.simulation.playbackLabel}</span>
        <Segmented<"auto" | "manual">
          ariaLabel={t.simulation.playbackLabel}
          value={simulation.autoStep ? "auto" : "manual"}
          options={[
            { value: "auto", label: t.simulation.playbackAuto },
            { value: "manual", label: t.simulation.playbackManual },
          ]}
          onChange={(mode) => simulation.setAutoStep(mode === "auto")}
        />
        {!simulation.autoStep && (
          <Button size="sm" variant="quiet" onClick={simulation.advance}>
            {t.simulation.advance}
          </Button>
        )}
      </div>

      {selectedDevice && (
        <Button
          size="sm"
          variant="quiet"
          onClick={() => simulation.setDeviceConnected(selectedDevice.id, !isConnected)}
        >
          {isConnected ? t.simulation.disconnect : t.simulation.connect}
        </Button>
      )}
    </div>
  );
}

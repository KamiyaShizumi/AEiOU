// SPDX-License-Identifier: GPL-3.0-or-later

import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import type { MockScenario } from "../../../shared/frontend/mock.ts";
import { useBackendSnapshot, useSimulationController } from "../backend/context.tsx";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "./ui/Button.tsx";
import { SegmentedControl } from "./ui/SegmentedControl.tsx";
import { Select } from "./ui/Select.tsx";

export function SimulationHarness({
  open,
  selectedDevice,
}: {
  readonly open: boolean;
  readonly selectedDevice?: DeviceSnapshot;
}) {
  const snapshot = useBackendSnapshot();
  const simulation = useSimulationController();
  const { t } = useI18n();

  if (snapshot.source !== "simulated" || !simulation || !open) {
    return null;
  }

  const scenarioOptions: readonly { value: MockScenario; label: string }[] = [
    { value: "ready", label: t.simulation.scenarios.ready },
    { value: "empty", label: t.simulation.scenarios.empty },
    { value: "trust_required", label: t.simulation.scenarios.trust_required },
    { value: "disconnected", label: t.simulation.scenarios.disconnected },
  ];

  const isConnected = selectedDevice?.connection === "connected";

  return (
    <div className="sim-bar" role="region" aria-label={t.simulation.label}>
      <span className="badge badge-sim">{t.simulation.label}</span>

      <div className="sim-bar-group">
        <span className="sim-bar-label">{t.simulation.scenario}</span>
        <Select
          size="sm"
          ariaLabel={t.simulation.scenario}
          value={simulation.scenario}
          options={scenarioOptions}
          onChange={simulation.setScenario}
        />
      </div>

      <div className="sim-bar-group">
        <span className="sim-bar-label">{t.simulation.playback}</span>
        <SegmentedControl
          ariaLabel={t.simulation.playback}
          value={simulation.autoStep ? "auto" : "manual"}
          options={[
            { value: "auto", label: t.simulation.playbackAuto },
            { value: "manual", label: t.simulation.playbackManual },
          ]}
          onChange={(mode) => simulation.setAutoStep(mode === "auto")}
        />
        {!simulation.autoStep && (
          <Button size="sm" onClick={simulation.advance}>
            {t.simulation.advanceStep}
          </Button>
        )}
      </div>

      {selectedDevice && (
        <div className="sim-bar-group">
          <Button
            size="sm"
            onClick={() => simulation.setDeviceConnected(selectedDevice.id, !isConnected)}
          >
            {isConnected ? t.simulation.disconnect : t.simulation.connect}
          </Button>
        </div>
      )}
    </div>
  );
}

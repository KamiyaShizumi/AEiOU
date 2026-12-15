// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useState } from "react";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { findMeasurement } from "../backend/format.ts";
import { useI18n } from "../i18n/context.tsx";
import { LockIcon } from "../ui/Icon.tsx";

export function DevicePortrait({ device }: { readonly device: DeviceSnapshot }) {
  const { t } = useI18n();
  const isTablet = device.id.includes("tablet") || Boolean(device.model?.includes("iPad"));
  const isDisconnected = device.connection === "disconnected";
  const needsTrust = device.connection === "connected" && device.trust !== "trusted";
  const battery = findMeasurement(device, "battery_level_percent");
  const hasLevel = battery && battery.status !== "unavailable";
  const targetPercent = hasLevel ? Math.max(0, Math.min(100, battery.value)) : 0;

  const [mountedLevel, setMountedLevel] = useState(0);
  useEffect(() => {
    const id = requestAnimationFrame(() => setMountedLevel(targetPercent));
    return () => cancelAnimationFrame(id);
  }, [targetPercent, device.id]);

  return (
    <div className="portrait-wrap">
      <div
        className={[
          "portrait-frame",
          isTablet ? "is-tablet" : "",
          isDisconnected ? "is-disconnected" : "",
        ]
          .filter(Boolean)
          .join(" ")}
        aria-label={device.model ?? t.device.unknownModel}
      >
        <div className="portrait-notch" aria-hidden="true" />
        <div className="portrait-screen">
          {!needsTrust && hasLevel && (
            <div
              className="portrait-liquid"
              style={{ height: `${mountedLevel}%` }}
              aria-hidden="true"
            >
              <div className="portrait-liquid-surface" />
            </div>
          )}

          <div className="portrait-overlay">
            {needsTrust ? (
              <>
                <LockIcon size={24} />
                <span className="portrait-trust-note">{t.device.unlockPrompt}</span>
              </>
            ) : hasLevel ? (
              <>
                <span className="portrait-percent">{battery.value}%</span>
                {isDisconnected && (
                  <span className="portrait-caption">{t.device.lastReading}</span>
                )}
              </>
            ) : (
              <span className="portrait-trust-note">{t.device.batteryUnavailable}</span>
            )}
          </div>
        </div>
      </div>

      <span
        className={[
          "pill",
          isDisconnected
            ? "pill-danger"
            : device.trust === "trusted"
              ? "pill-aqua"
              : "pill-warn",
        ].join(" ")}
      >
        {isDisconnected ? t.device.disconnected : t.device.trust[device.trust]}
      </span>
    </div>
  );
}

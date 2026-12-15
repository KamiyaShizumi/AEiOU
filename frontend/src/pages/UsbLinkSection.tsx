// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceSnapshot } from "../../../shared/frontend/contract.ts";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import { FactList } from "../ui/FactList.tsx";

export interface UsbLink {
  speed: "low" | "full" | "high" | "super" | "super_plus" | "unknown" | "disconnected";
  source: "hub_ex" | "hub_ex_v2" | null;
  portSupportsUsb3: boolean | null;
  deviceCapability: "super" | "super_plus" | null;
  portIsUsbC: boolean | null;
}

export function UsbLinkSection({ device, discoveryIssue, synthetic, onReading }: {
  readonly device?: DeviceSnapshot;
  readonly discoveryIssue?: string;
  readonly synthetic: boolean;
  readonly onReading: (value: UsbLink | undefined) => void;
}) {
  const { t, locale } = useI18n();
  const labels = workflowCopy(locale).usbLink;
  const [reading, setReading] = useState(false);
  const [link, setLink] = useState<UsbLink>();
  const [failed, setFailed] = useState(false);
  const reasons = t.backups.disabledReasons;
  const blocked = discoveryIssue ?? (!device ? reasons.noDevice
    : device.connection === "disconnected" ? reasons.disconnected
    : device.trust === "trust_required" ? reasons.trustRequired
    : device.trust === "locked" ? reasons.locked
    : device.trust !== "trusted" ? reasons.unknownTrust : undefined);
  const disconnected = device?.connection === "disconnected" || link?.speed === "disconnected";
  const state = discoveryIssue ? labels.unknown : !device ? labels.noDevice
    : disconnected ? labels.disconnected : labels.connected;
  const readingForDevice = blocked || disconnected ? undefined : link;
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  async function read() {
    if (!device || blocked || reading) return;
    setReading(true);
    setFailed(false);
    setLink(undefined);
    onReading(undefined);
    try {
      const result = await invoke<UsbLink>("read_usb_link", { deviceId: device.id });
      if (mounted.current) {
        setLink(result);
        onReading(result);
      }
    } catch {
      if (mounted.current) setFailed(true);
    } finally {
      if (mounted.current) setReading(false);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={reading}>
      <h2 className="section-heading">{labels.title}</h2>
      {synthetic && <p className="page-sub">{workflowCopy(locale).synthetic}</p>}
      <Button variant="quiet" disabled={Boolean(blocked) || reading} onClick={() => void read()}>{labels.read}</Button>
      <p className="page-sub" role="status">{blocked ?? (reading ? labels.reading : failed ? labels.failed
        : disconnected ? reasons.disconnected : link?.speed === "unknown" ? labels.unknownLink : undefined)}</p>
      <FactList rows={[{ key: "connection", label: labels.connection, value: state }]} />
      {readingForDevice && (
        <FactList rows={[
          { key: "speed", label: labels.current, value: labels.speeds[readingForDevice.speed], source: readingForDevice.source
            ? (readingForDevice.source === "hub_ex_v2" ? "Windows USB hub (EX_V2)" : "Windows USB hub (EX)") : undefined },
          { key: "device", label: labels.capability, value: readingForDevice.deviceCapability
            ? labels.speeds[readingForDevice.deviceCapability] : labels.unknown,
            source: readingForDevice.deviceCapability ? "Windows USB hub (EX_V2)" : undefined },
          { key: "connector", label: labels.connector, value: readingForDevice.portIsUsbC ? "USB-C" : labels.unknown,
            source: readingForDevice.portIsUsbC ? "Windows USB hub (port properties)" : undefined },
          { key: "port", label: labels.port, value: readingForDevice.portSupportsUsb3 === null ? labels.unknown
            : readingForDevice.portSupportsUsb3 ? labels.usb3 : labels.noUsb3,
            source: readingForDevice.portSupportsUsb3 === null ? undefined : "Windows USB hub (EX_V2)" },
        ]} />
      )}
      {readingForDevice && <p className="page-sub">{labels.cableUnavailable}</p>}
    </section>
  );
}

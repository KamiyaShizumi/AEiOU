# SPDX-License-Identifier: GPL-3.0-or-later

from dataclasses import replace

from .contract import (
    Availability,
    BackupEvent,
    DeviceEvent,
    DeviceEventKind,
    DeviceSnapshot,
    Measurement,
    MeasurementKind,
    TaskError,
    TaskState,
    Trust,
)


def device_events() -> tuple[DeviceEvent, ...]:
    phone_id = "sim-phone"
    tablet_id = "sim-tablet"
    unknown = DeviceSnapshot(Trust.UNKNOWN, None, None)
    trust_required = replace(unknown, trust=Trust.TRUST_REQUIRED)
    trusted = DeviceSnapshot(
        Trust.TRUSTED,
        "Simulated iPad",
        "18.0",
        (
            Measurement(MeasurementKind.BATTERY_LEVEL_PERCENT, Availability.AVAILABLE, 72),
            Measurement(MeasurementKind.BATTERY_NET_POWER_W, Availability.AVAILABLE, 0),
            Measurement(MeasurementKind.USB_PORT_OUTPUT_POWER_W, Availability.UNAVAILABLE, None),
            Measurement(MeasurementKind.USB_DEVICE_INPUT_POWER_W, Availability.UNAVAILABLE, None),
            Measurement(MeasurementKind.USB_PD_NEGOTIATED_LIMIT_W, Availability.AVAILABLE, 9),
            Measurement(MeasurementKind.USB_LINK_SPEED_MBPS, Availability.AVAILABLE, 480),
        ),
    )
    return (
        DeviceEvent(1, DeviceEventKind.CONNECTED, phone_id, unknown),
        DeviceEvent(2, DeviceEventKind.UPDATED, phone_id, trust_required),
        DeviceEvent(3, DeviceEventKind.CONNECTED, tablet_id, trusted),
        DeviceEvent(4, DeviceEventKind.DISCONNECTED, tablet_id, None),
        DeviceEvent(5, DeviceEventKind.CONNECTED, tablet_id, trusted),
    )


def backup_events(result: TaskState) -> tuple[BackupEvent, ...]:
    first = BackupEvent(1, "sim-backup", "sim-tablet", TaskState.PREPARING, 0)
    transferring = replace(first, sequence=2, state=TaskState.TRANSFERRING, bytes_transferred=4096)
    if result == TaskState.FAILED:
        terminal = replace(
            transferring, sequence=3, state=result, error=TaskError.DEVICE_DISCONNECTED
        )
        return first, transferring, terminal
    if result == TaskState.CANCELLED:
        return first, transferring, replace(transferring, sequence=3, state=result)
    if result != TaskState.COMPLETED:
        raise ValueError("invalid simulated backup result")
    committing = replace(transferring, sequence=3, state=TaskState.COMMITTING)
    verifying = replace(committing, sequence=4, state=TaskState.VERIFYING)
    return first, transferring, committing, verifying, replace(verifying, sequence=5, state=result)

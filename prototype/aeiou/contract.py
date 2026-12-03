# SPDX-License-Identifier: GPL-3.0-or-later

from dataclasses import dataclass
from enum import StrEnum


class Trust(StrEnum):
    UNKNOWN = "unknown"
    TRUST_REQUIRED = "trust_required"
    TRUSTED = "trusted"


class DeviceEventKind(StrEnum):
    CONNECTED = "connected"
    UPDATED = "updated"
    DISCONNECTED = "disconnected"


class MeasurementKind(StrEnum):
    BATTERY_LEVEL_PERCENT = "battery_level_percent"
    BATTERY_NET_POWER_W = "battery_net_power_w"
    USB_PORT_OUTPUT_POWER_W = "usb_port_output_power_w"
    USB_DEVICE_INPUT_POWER_W = "usb_device_input_power_w"
    USB_PD_NEGOTIATED_LIMIT_W = "usb_pd_negotiated_limit_w"
    USB_LINK_SPEED_MBPS = "usb_link_speed_mbps"


class Availability(StrEnum):
    AVAILABLE = "available"
    UNAVAILABLE = "unavailable"


@dataclass(frozen=True, slots=True)
class Measurement:
    kind: MeasurementKind
    status: Availability
    value: int | float | None


@dataclass(frozen=True, slots=True)
class DeviceSnapshot:
    trust: Trust
    model: str | None
    os_version: str | None
    measurements: tuple[Measurement, ...] = ()


@dataclass(frozen=True, slots=True)
class DeviceEvent:
    sequence: int
    kind: DeviceEventKind
    device_id: str
    device: DeviceSnapshot | None


class TaskState(StrEnum):
    PREPARING = "preparing"
    TRANSFERRING = "transferring"
    COMMITTING = "committing"
    VERIFYING = "verifying"
    COMPLETED = "completed"
    FAILED = "failed"
    CANCELLED = "cancelled"


class TaskError(StrEnum):
    DEVICE_DISCONNECTED = "device_disconnected"


@dataclass(frozen=True, slots=True)
class BackupEvent:
    sequence: int
    task_id: str
    device_id: str
    state: TaskState
    bytes_transferred: int
    error: TaskError | None = None

# SPDX-License-Identifier: GPL-3.0-or-later

import ctypes
import re
from collections.abc import Iterable, Iterator
from ctypes import wintypes

DIGCF_PRESENT = 0x02
DIGCF_ALLCLASSES = 0x04
SPDRP_HARDWAREID = 0x01
REG_MULTI_SZ = 7
ERROR_INVALID_DATA = 13
ERROR_INSUFFICIENT_BUFFER = 122
ERROR_NO_MORE_ITEMS = 259
LOAD_LIBRARY_SEARCH_SYSTEM32 = 0x800
INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value
MAX_HARDWARE_ID_BYTES = 65536

APPLE_HARDWARE_ID = re.compile(r"USB\\VID_05AC&PID_([0-9A-F]{4})(?:&REV_[0-9A-F]{4})?")
USB_PRODUCT_ID = re.compile(r"[0-9A-F]{4}")


class Guid(ctypes.Structure):
    _fields_ = [
        ("data1", wintypes.DWORD),
        ("data2", wintypes.WORD),
        ("data3", wintypes.WORD),
        ("data4", ctypes.c_ubyte * 8),
    ]


class DeviceInfoData(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD),
        ("class_guid", Guid),
        ("dev_inst", wintypes.DWORD),
        ("reserved", ctypes.c_size_t),
    ]


def parse_product_id(value: str) -> str:
    normalized = value.upper()
    if not USB_PRODUCT_ID.fullmatch(normalized):
        raise ValueError("expected four hexadecimal digits")
    return normalized


def count_candidates(hardware_ids: Iterable[tuple[str, ...]], product_id: str) -> int:
    product_id = parse_product_id(product_id)
    count = 0
    for device_ids in hardware_ids:
        for hardware_id in device_ids:
            match = APPLE_HARDWARE_ID.fullmatch(hardware_id.upper())
            if match is not None and match[1] == product_id:
                count += 1
                break
    return count


def load_setupapi():
    library = ctypes.WinDLL(
        "setupapi.dll", winmode=LOAD_LIBRARY_SEARCH_SYSTEM32, use_last_error=True
    )
    device_info = ctypes.POINTER(DeviceInfoData)
    dword_ptr = ctypes.POINTER(wintypes.DWORD)

    library.SetupDiGetClassDevsW.argtypes = [
        ctypes.POINTER(Guid), wintypes.LPCWSTR, wintypes.HWND, wintypes.DWORD
    ]
    library.SetupDiGetClassDevsW.restype = wintypes.HANDLE
    library.SetupDiEnumDeviceInfo.argtypes = [wintypes.HANDLE, wintypes.DWORD, device_info]
    library.SetupDiEnumDeviceInfo.restype = wintypes.BOOL
    library.SetupDiGetDeviceRegistryPropertyW.argtypes = [
        wintypes.HANDLE, device_info, wintypes.DWORD, dword_ptr,
        ctypes.POINTER(ctypes.c_ubyte), wintypes.DWORD, dword_ptr,
    ]
    library.SetupDiGetDeviceRegistryPropertyW.restype = wintypes.BOOL
    library.SetupDiDestroyDeviceInfoList.argtypes = [wintypes.HANDLE]
    library.SetupDiDestroyDeviceInfoList.restype = wintypes.BOOL
    return library


def read_hardware_ids(library, handle, info: DeviceInfoData) -> tuple[str, ...]:
    size = wintypes.DWORD()
    property_type = wintypes.DWORD()
    get_property = library.SetupDiGetDeviceRegistryPropertyW
    if get_property(handle, ctypes.byref(info), SPDRP_HARDWAREID, None, None, 0, ctypes.byref(size)):
        return ()
    error = ctypes.get_last_error()
    if error == ERROR_INVALID_DATA:
        return ()
    if error != ERROR_INSUFFICIENT_BUFFER:
        raise ctypes.WinError(error)
    if not 0 < size.value <= MAX_HARDWARE_ID_BYTES:
        raise OSError("invalid hardware ID property size")

    buffer = (ctypes.c_ubyte * size.value)()
    if not get_property(
        handle, ctypes.byref(info), SPDRP_HARDWAREID, ctypes.byref(property_type),
        buffer, len(buffer), ctypes.byref(size),
    ):
        raise ctypes.WinError(ctypes.get_last_error())
    if property_type.value != REG_MULTI_SZ or not 0 < size.value <= len(buffer):
        raise OSError("invalid hardware ID property")
    try:
        values = bytes(buffer[:size.value]).decode("utf-16-le").split("\0")
    except UnicodeDecodeError as exc:
        raise OSError("invalid hardware ID encoding") from exc
    return tuple(value for value in values if value)


def present_usb_hardware_ids() -> Iterator[tuple[str, ...]]:
    library = load_setupapi()
    handle = library.SetupDiGetClassDevsW(None, "USB", None, DIGCF_PRESENT | DIGCF_ALLCLASSES)
    if handle is None or handle == INVALID_HANDLE_VALUE:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        index = 0
        info = DeviceInfoData(size=ctypes.sizeof(DeviceInfoData))
        while library.SetupDiEnumDeviceInfo(handle, index, ctypes.byref(info)):
            yield read_hardware_ids(library, handle, info)
            index += 1
        error = ctypes.get_last_error()
        if error != ERROR_NO_MORE_ITEMS:
            raise ctypes.WinError(error)
    finally:
        library.SetupDiDestroyDeviceInfoList(handle)

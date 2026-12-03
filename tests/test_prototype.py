# SPDX-License-Identifier: GPL-3.0-or-later

import ctypes
import json
import os
import sqlite3
import subprocess
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from ctypes import wintypes
from io import StringIO
from pathlib import Path
from unittest.mock import patch

from aeiou.cli import main
from aeiou.windows_usb import (
    DeviceInfoData,
    count_candidates,
    load_setupapi,
    parse_product_id,
    present_usb_hardware_ids,
    read_hardware_ids,
)
from scripts.build_prototype import next_version, reserve_version

ROOT = Path(__file__).resolve().parents[1]


class SimulationTests(unittest.TestCase):
    def simulate(self, result):
        output = StringIO()
        with redirect_stdout(output):
            self.assertEqual(main(["simulate", "--backup-result", result]), 0)
        payload = json.loads(output.getvalue())
        self.assertEqual(payload["product"], "AEiOU")
        self.assertEqual(payload["contract_version"], "0.1.0")
        self.assertEqual(payload["source"], "simulated")
        return payload

    def test_connection_trust_and_reconnection(self):
        first, updated, connected, disconnected, reconnected = self.simulate("completed")[
            "device_events"
        ]
        self.assertEqual(first["device"]["trust"], "unknown")
        self.assertEqual(updated["device"]["trust"], "trust_required")
        self.assertEqual(updated["device"]["measurements"], [])
        self.assertEqual(connected["device"]["trust"], "trusted")
        self.assertNotEqual(first["device_id"], connected["device_id"])
        self.assertEqual(disconnected["kind"], "disconnected")
        self.assertIsNone(disconnected["device"])
        self.assertEqual(reconnected["device"], connected["device"])
        self.assertEqual(reconnected["device_id"], connected["device_id"])

    def test_power_limit_zero_and_unavailable_are_distinct(self):
        connected = self.simulate("completed")["device_events"][2]
        samples = {item["kind"]: item for item in connected["device"]["measurements"]}
        self.assertEqual(samples["battery_net_power_w"]["value"], 0)
        self.assertEqual(samples["battery_net_power_w"]["status"], "available")
        self.assertEqual(samples["usb_pd_negotiated_limit_w"]["value"], 9)
        for kind in ("usb_port_output_power_w", "usb_device_input_power_w"):
            self.assertEqual(samples[kind]["status"], "unavailable")
            self.assertIsNone(samples[kind]["value"])

    def test_completed_backup_follows_commit_and_verification(self):
        events = self.simulate("completed")["backup_events"]
        self.assertEqual(
            [event["state"] for event in events],
            ["preparing", "transferring", "committing", "verifying", "completed"],
        )
        self.assertEqual([event["sequence"] for event in events], [1, 2, 3, 4, 5])
        self.assertEqual(events[-1]["bytes_transferred"], 4096)

    def test_failed_and_cancelled_backups_remain_terminal(self):
        for result, error in (("failed", "device_disconnected"), ("cancelled", None)):
            with self.subTest(result=result):
                events = self.simulate(result)["backup_events"]
                self.assertEqual(
                    [event["state"] for event in events], ["preparing", "transferring", result]
                )
                self.assertEqual(events[-1]["error"], error)

    def test_simulation_runs_with_python_socket_and_child_process_calls_blocked(self):
        guard = '''
import runpy
import sys

def block(event, args):
    if event.startswith(("socket.", "subprocess.")) or event == "os.system":
        raise RuntimeError(event)

sys.addaudithook(block)
sys.argv = ["prototype", "simulate"]
runpy.run_path("prototype", run_name="__main__")
'''
        process = subprocess.run(
            [sys.executable, "-B", "-c", guard],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        )
        self.assertEqual(json.loads(process.stdout)["source"], "simulated")


class WindowsUsbTests(unittest.TestCase):
    def test_product_filter_ignores_interfaces_and_other_vendors(self):
        hardware_ids = (
            (r"USB\VID_05AC&PID_12AB&REV_0123", r"USB\VID_05AC&PID_12AB"),
            (r"USB\VID_05AC&PID_12AB&MI_00",),
            (r"USB\VID_05AD&PID_12AB",),
            (r"USB\VID_05AC&PID_12AC",),
            (r"usb\vid_05ac&pid_12ab",),
            (r"USB\VID_05AC&PID_12ABX",),
        )
        self.assertEqual(count_candidates(hardware_ids, "12ab"), 2)
        self.assertEqual(count_candidates(hardware_ids, "FFFF"), 0)

    def test_product_id_requires_four_hex_digits(self):
        self.assertEqual(parse_product_id("ab09"), "AB09")
        for value in ("AB5", "0x12AB", "12AZ", " 12AB"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                parse_product_id(value)

    @unittest.skipUnless(sys.platform == "win32", "Windows SetupAPI only")
    def test_setupapi_symbols_load_without_enumeration(self):
        library = load_setupapi()
        self.assertTrue(library.SetupDiGetClassDevsW)
        self.assertTrue(library.SetupDiGetDeviceRegistryPropertyW)
        self.assertEqual(ctypes.sizeof(DeviceInfoData), 32 if ctypes.sizeof(ctypes.c_void_p) == 8 else 28)

    @unittest.skipUnless(sys.platform == "win32", "Windows property layout only")
    def test_hardware_id_property_uses_reported_size_and_decodes_multi_string(self):
        ids = (r"USB\VID_05AC&PID_12AB", r"USB\VID_05AC&PID_12AB&REV_0001")
        encoded = ("\0".join(ids) + "\0\0").encode("utf-16-le")

        def get_property(handle, info, prop, property_type, data, size, required_size):
            ctypes.cast(required_size, ctypes.POINTER(wintypes.DWORD)).contents.value = len(encoded)
            if data is None:
                return False
            self.assertEqual(size, len(encoded))
            ctypes.cast(property_type, ctypes.POINTER(wintypes.DWORD)).contents.value = 7
            ctypes.memmove(data, encoded, size)
            return True

        with patch("aeiou.windows_usb.ctypes.get_last_error", return_value=122):
            with patch("aeiou.windows_usb.load_setupapi") as load:
                library = load.return_value
                library.SetupDiGetDeviceRegistryPropertyW.side_effect = get_property
                self.assertEqual(read_hardware_ids(library, 42, DeviceInfoData()), ids)

    @unittest.skipUnless(sys.platform == "win32", "Windows error codes only")
    def test_scan_releases_handle_after_unexpected_error(self):
        with patch("aeiou.windows_usb.load_setupapi") as load:
            library = load.return_value
            library.SetupDiGetClassDevsW.return_value = 42
            library.SetupDiEnumDeviceInfo.return_value = False
            with patch("aeiou.windows_usb.ctypes.get_last_error", return_value=5):
                with self.assertRaises(OSError):
                    list(present_usb_hardware_ids())
        library.SetupDiDestroyDeviceInfoList.assert_called_once_with(42)

    @unittest.skipUnless(sys.platform == "win32", "Windows USB CLI only")
    def test_scan_error_is_structured_and_never_emits_partial_results(self):
        stdout, stderr = StringIO(), StringIO()

        def fail_after_first_candidate():
            yield (r"USB\VID_05AC&PID_12AB",)
            raise OSError("private diagnostic text")

        with patch(
            "aeiou.windows_usb.present_usb_hardware_ids", side_effect=fail_after_first_candidate
        ):
            with redirect_stdout(stdout), redirect_stderr(stderr):
                self.assertEqual(main(["windows-usb", "--product-id", "12ab"]), 1)
        self.assertEqual(stdout.getvalue(), "")
        self.assertNotIn("private diagnostic text", stderr.getvalue())
        self.assertEqual(json.loads(stderr.getvalue())["error"]["code"], "usb_enumeration_failed")


class LayoutTests(unittest.TestCase):
    def test_source_layout_is_relative_to_entry_point(self):
        process = subprocess.run(
            [sys.executable, "-B", os.fspath(ROOT / "prototype"), "layout"],
            cwd=ROOT / "tests",
            capture_output=True,
            text=True,
            check=True,
        )
        layout = json.loads(process.stdout)
        self.assertEqual(Path(layout["app_directory"]), ROOT)
        self.assertEqual(Path(layout["data_directory"]), ROOT / "data")


class VersionTests(unittest.TestCase):
    def test_rolls_over_to_next_patch(self):
        self.assertEqual(next_version((0, 0, 0, 0)), "0.0.0.001")
        self.assertEqual(next_version((1, 2, 3, 999)), "1.2.4.001")

    def test_failed_build_reservation_is_never_reused(self):
        ledger = sqlite3.connect(":memory:")
        self.addCleanup(ledger.close)
        ledger.execute("CREATE TABLE builds (id INTEGER PRIMARY KEY, version TEXT NOT NULL UNIQUE)")
        with patch("scripts.build_prototype.archive_version", return_value=(0, 0, 0, 0)):
            self.assertEqual(reserve_version(ledger, ROOT / ".work" / "unused.pyz"), (1, "0.0.0.001"))
            self.assertEqual(reserve_version(ledger, ROOT / ".work" / "unused.pyz"), (2, "0.0.0.002"))

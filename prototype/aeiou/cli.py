# SPDX-License-Identifier: GPL-3.0-or-later

import argparse
import json
import platform
import sys
from dataclasses import asdict
from importlib.resources import files
from pathlib import Path

from . import CONTRACT_VERSION, PRODUCT_NAME
from .contract import TaskState
from .simulation import backup_events, device_events


def emit(source: str, *, stream=None, **fields) -> None:
    payload = {"product": PRODUCT_NAME, "contract_version": CONTRACT_VERSION, "source": source}
    print(json.dumps(payload | fields, ensure_ascii=True, allow_nan=False), file=stream)


def app_directory(entry: str) -> Path:
    path = Path(entry).resolve()
    return path.parent.parent if path.name == "__main__.py" else path.parent


def usb_probe(product_id: str) -> int:
    if sys.platform != "win32":
        emit("windows_setupapi", stream=sys.stderr, error={"code": "unsupported_platform"})
        return 1
    from .windows_usb import count_candidates, present_usb_hardware_ids

    try:
        count = count_candidates(present_usb_hardware_ids(), product_id)
    except OSError as exc:
        emit(
            "windows_setupapi",
            stream=sys.stderr,
            error={"code": "usb_enumeration_failed", "winerror": getattr(exc, "winerror", None)},
        )
        return 1
    emit("windows_setupapi", product_id=product_id, apple_usb_candidate_count=count)
    return 0


def usb_product_id(value: str) -> str:
    from .windows_usb import parse_product_id

    try:
        return parse_product_id(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(str(exc)) from None


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog=PRODUCT_NAME)
    metadata_file = files(__package__).joinpath("build.json")
    display_version = "source"
    if metadata_file.is_file():
        metadata = json.loads(metadata_file.read_text(encoding="utf-8"))
        display_version = f"{metadata['version']} ({metadata['utc_iso_week']})"
    parser.add_argument("--version", action="version", version=f"{PRODUCT_NAME} {display_version}")
    commands = parser.add_subparsers(dest="command", required=True)
    simulation = commands.add_parser("simulate", help="emit deterministic synthetic events")
    simulation.add_argument(
        "--backup-result",
        type=TaskState,
        choices=(TaskState.COMPLETED, TaskState.FAILED, TaskState.CANCELLED),
        default=TaskState.COMPLETED,
    )
    commands.add_parser("host", help="show local operating system and Python versions")
    commands.add_parser("layout", help="show the proposed portable data directory")
    usb = commands.add_parser("windows-usb", help="count local Apple USB candidates by product ID")
    usb.add_argument("--product-id", type=usb_product_id, required=True)
    args = parser.parse_args(argv)

    if args.command == "simulate":
        emit(
            "simulated",
            device_events=[asdict(event) for event in device_events()],
            backup_events=[asdict(event) for event in backup_events(args.backup_result)],
        )
    elif args.command == "host":
        emit(
            "local_host",
            os=platform.system(),
            windows_build=sys.getwindowsversion().build if sys.platform == "win32" else None,
            architecture=platform.machine(),
            python=platform.python_version(),
        )
    elif args.command == "layout":
        root = app_directory(sys.argv[0])
        emit("local_layout", app_directory=str(root), data_directory=str(root / "data"))
    else:
        return usb_probe(args.product_id)
    return 0

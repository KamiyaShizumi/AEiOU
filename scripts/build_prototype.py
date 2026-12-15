# SPDX-License-Identifier: GPL-3.0-or-later

import hashlib
import json
import sqlite3
import subprocess
import sys
from contextlib import closing
from datetime import datetime, timezone
from pathlib import Path
from tempfile import NamedTemporaryFile
from zipapp import create_archive
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
# The desktop package version is the common major/minor/patch source.
VERSION_BASE = tuple(
    int(part) for part in json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))["version"].split(".")
)
if len(VERSION_BASE) != 3 or any(part < 0 or part > 65535 for part in VERSION_BASE):
    raise ValueError("The AEiOU version base must have three Windows-compatible numeric components.")
METADATA = "aeiou/build.json"


def version_parts(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.split("."))


def next_version(previous: tuple[int, ...]) -> str:
    major, minor, patch, build = max(previous, (*VERSION_BASE, 0))
    if build == 999:
        patch += 1
        build = 0
    return f"{major}.{minor}.{patch}.{build + 1:03d}"


def archive_version(archive: Path) -> tuple[int, ...]:
    if not archive.exists():
        return (*VERSION_BASE, 0)
    with ZipFile(archive) as package:
        version = json.loads(package.read(METADATA))["version"]
    return version_parts(version)


def reserve_version(
    ledger: sqlite3.Connection, archive: Path, minimum: tuple[int, ...] = (*VERSION_BASE, 0),
) -> tuple[int, str]:
    with ledger:
        ledger.execute("BEGIN IMMEDIATE")
        latest = ledger.execute("SELECT version FROM builds ORDER BY id DESC LIMIT 1").fetchone()
        previous = max(archive_version(archive), minimum)
        if latest:
            previous = max(previous, version_parts(latest[0]))
        version = next_version(previous)
        reservation = ledger.execute("INSERT INTO builds(version) VALUES (?)", (version,))
        return reservation.lastrowid, version


def git(*args: str) -> str:
    return subprocess.check_output(
        ["git", *args], cwd=ROOT, text=True, timeout=10
    ).strip()


def build_metadata(version: str, configuration: str, paths: list[str]) -> dict:
    now = datetime.now(timezone.utc)
    iso_week = now.isocalendar()
    # Isolated source bundles have no checkout. Never attribute an ancestor
    # repository's commit to the candidate or mark the bundle as a clean release.
    checkout = (ROOT / ".git").exists()
    return {
        "version": version,
        "utc_iso_week": f"{iso_week.year}.{iso_week.week:02d}",
        "built_at_utc": now.isoformat(timespec="seconds"),
        "git_commit": git("rev-parse", "HEAD") if checkout else "unavailable",
        "source_modified": not checkout or bool(git(
            "status", "--porcelain", "--untracked-files=all", "--", *paths
        )),
        "configuration": configuration,
    }


def open_build_ledger(directory: Path) -> sqlite3.Connection:
    ledger = sqlite3.connect(directory / "prototype-builds.sqlite3", timeout=30)
    try:
        ledger.execute(
            "CREATE TABLE IF NOT EXISTS builds "
            "(id INTEGER PRIMARY KEY, version TEXT NOT NULL UNIQUE, metadata TEXT, sha256 TEXT)"
        )
    except BaseException:
        ledger.close()
        raise
    return ledger


def build_archive(staged: Path, version: str) -> dict:
    metadata = build_metadata(version, "phase-0-python-zipapp", ["prototype", "scripts/build_prototype.py"])
    create_archive(
        ROOT / "prototype",
        staged,
        compressed=True,
        filter=lambda path: path.name != "__pycache__" and (path.is_dir() or path.suffix == ".py"),
    )
    with ZipFile(staged, "a", compression=ZIP_DEFLATED) as package:
        package.writestr(METADATA, json.dumps(metadata, sort_keys=True))
    with ZipFile(staged) as package:
        if package.testzip() is not None:
            raise ValueError("invalid prototype archive")
    result = subprocess.check_output(
        [sys.executable, "-B", str(staged), "--version"], cwd=ROOT, text=True, timeout=10,
    ).strip()
    if result != f"AEiOU {version} ({metadata['utc_iso_week']})":
        raise ValueError("prototype version does not match build metadata")
    return metadata


def main() -> None:
    build_directory = ROOT / ".work"
    build_directory.mkdir(exist_ok=True)
    destination = build_directory / "AEiOU.pyz"
    with closing(open_build_ledger(build_directory)) as ledger:
        build_id, version = reserve_version(ledger, destination)
        with NamedTemporaryFile(dir=build_directory, suffix=".pyz", delete=False) as temporary:
            staged = Path(temporary.name)
        try:
            metadata = build_archive(staged, version)
            digest = hashlib.sha256(staged.read_bytes()).hexdigest()
            with ledger:
                ledger.execute("BEGIN IMMEDIATE")
                published = version_parts(version) > archive_version(destination)
                if published:
                    staged.replace(destination)
                ledger.execute(
                    "UPDATE builds SET metadata = ?, sha256 = ? WHERE id = ?",
                    (json.dumps(metadata, sort_keys=True), digest, build_id),
                )
        finally:
            staged.unlink(missing_ok=True)
    print(f"AEiOU {version}: {destination}" if published else f"AEiOU {version}: newer build retained")


if __name__ == "__main__":
    main()

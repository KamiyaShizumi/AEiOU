# SPDX-License-Identifier: GPL-3.0-or-later

from contextlib import closing
from ctypes import create_unicode_buffer, WinDLL
from hashlib import sha256
import json
import os
import shlex
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tomllib
from tempfile import NamedTemporaryFile, TemporaryDirectory

from scripts.build_prototype import ROOT, VERSION_BASE, build_metadata, open_build_ledger, reserve_version, version_parts

WORK = ROOT / ".work"
TARGET = "x86_64-pc-windows-msvc"
NATIVE = ROOT / "src-tauri"
UNPACK = ROOT / "build" / "AEiOU-Unpack-x64"
LEGACY_UNPACK = WORK / UNPACK.name


def windows_executable_version(executable: Path) -> tuple[int, int, int, int]:
    from ctypes import WinDLL, POINTER, byref, c_void_p, cast, create_string_buffer, wintypes

    version_dll = WinDLL("version.dll", winmode=0x800)
    size_for = version_dll.GetFileVersionInfoSizeW
    size_for.argtypes = [wintypes.LPCWSTR, POINTER(wintypes.DWORD)]
    size_for.restype = wintypes.DWORD
    get_info = version_dll.GetFileVersionInfoW
    get_info.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, c_void_p]
    get_info.restype = wintypes.BOOL
    query = version_dll.VerQueryValueW
    query.argtypes = [c_void_p, wintypes.LPCWSTR, POINTER(c_void_p), POINTER(wintypes.UINT)]
    query.restype = wintypes.BOOL

    size = size_for(os.fspath(executable), None)
    if not size:
        raise ValueError("AEiOU executable has no Windows version resource.")
    buffer = create_string_buffer(size)
    info = c_void_p()
    length = wintypes.UINT()
    if not get_info(os.fspath(executable), 0, size, buffer) or not query(
        buffer, "\\", byref(info), byref(length)
    ) or length.value < 16:
        raise ValueError("AEiOU executable has an invalid Windows version resource.")
    signature, _, version_ms, version_ls = cast(info, POINTER(wintypes.DWORD))[:4]
    if signature != 0xFEEF04BD:
        raise ValueError("AEiOU executable has an invalid fixed-version signature.")
    return version_ms >> 16, version_ms & 0xFFFF, version_ls >> 16, version_ls & 0xFFFF


def windows_path_spellings(path: Path) -> tuple[str, ...]:
    values = [os.fspath(path), os.fspath(path.resolve())]
    short_path = WinDLL("kernel32", winmode=0x800).GetShortPathNameW
    for value in tuple(values):
        needed = short_path(value, None, 0)
        if needed:
            buffer = create_unicode_buffer(needed)
            if short_path(value, buffer, needed):
                values.append(buffer.value)
    return tuple(dict.fromkeys(values))


def apply_release_path_overrides(env: dict[str, str]) -> None:
    # rustc uses the last matching prefix. Specific prefixes must follow home.
    temp = Path(env.get("TEMP", os.fspath(WORK)))
    pairs = [
        (Path(env.get("USERPROFILE", os.fspath(ROOT))), "/build/home"),
        (temp, "/build/temp"),
        (Path(env["CARGO_HOME"]), "/build/cargo"),
        (ROOT, "/build/aeiou"),
    ]
    rust_flags = env.pop("CARGO_ENCODED_RUSTFLAGS", "").split(chr(31))
    plain_flags = env.pop("RUSTFLAGS", "")
    rust_flags = [flag for flag in rust_flags if flag] or shlex.split(plain_flags)
    c_flags = []
    for path, replacement in pairs:
        # Windows tools may report either 8.3 aliases or the resolved spelling.
        for spelling in windows_path_spellings(path):
            for variant in dict.fromkeys((spelling, spelling.replace(chr(92), "/"))):
                rust_flags.append(f"--remap-path-prefix={variant}={replacement}")
            c_flags.append("/d1trimfile:" + spelling.rstrip(chr(92)) + chr(92))
    env["CARGO_ENCODED_RUSTFLAGS"] = chr(31).join(rust_flags)
    # MSVC's __FILE__ needs a C-side mapping; rustc flags cannot alter C literals.
    env["CL"] = " ".join(filter(None, (env.get("CL"), subprocess.list2cmdline(list(reversed(c_flags))))))


def verify_release_executable_paths(executable: Path, env: dict[str, str]) -> None:
    raw = executable.read_bytes().lower()
    for key in ("USERPROFILE", "CARGO_HOME", "TEMP"):
        if not env.get(key):
            continue
        path = Path(env[key])
        for value in windows_path_spellings(path):
            for spelling in (value, value.replace(chr(92), "/")):
                for encoding in ("utf-8", "utf-16le"):
                    if spelling.lower().encode(encoding) in raw:
                        raise ValueError(f"Release executable embeds the private {key} path.")


def cargo_config_args(env: dict[str, str]) -> list[str]:
    config = env.get("AEIOU_CARGO_CONFIG")
    if not config:
        return []
    config_path = Path(config)
    if not config_path.is_absolute() or not config_path.is_file():
        raise ValueError("AEIOU_CARGO_CONFIG must be an absolute path to an existing Cargo config.")
    return ["--config", os.fspath(config_path)]


def build_environment() -> tuple[Path, dict[str, str]]:
    env = os.environ.copy()
    local_cargo = WORK / "toolchains" / "cargo"
    installed = shutil.which("cargo.exe", path=env["PATH"])
    if installed is not None:
        cargo = Path(installed)
    else:
        cargo = local_cargo / "bin" / "cargo.exe"
        if not cargo.is_file():
            raise SystemExit("Activate the shared Windows x64 MSVC Rust toolchain. See docs/BUILD.md.")
        env["RUSTC"] = os.fspath(cargo.with_name("rustc.exe"))
        env["PATH"] = os.fspath(cargo.parent) + os.pathsep + env["PATH"]
    env.setdefault("CARGO_HOME", os.fspath(local_cargo))
    env.setdefault("RUSTUP_AUTO_INSTALL", "0")
    env.setdefault("AWS_LC_SYS_CFLAGS", "/utf-8 /std:c11")
    env.setdefault("AWS_LC_SYS_PREBUILT_NASM", "1")
    # ios-core enables AWS-LC transitively. Device TLS uses rustls with ring.
    env.setdefault("AWS_LC_SYS_NO_JITTER_ENTROPY", "1")
    env["CARGO_TARGET_DIR"] = os.fspath(WORK / "desktop-cargo-target")
    env["npm_config_update_notifier"] = "false"
    if env.get("AEIOU_RELEASE_REMAP") == "1":
        apply_release_path_overrides(env)
    return cargo, env


def build_and_verify(cargo: Path, env: dict[str, str], metadata: dict, scratch: Path) -> Path:
    env["AEIOU_BUILD_INFO"] = json.dumps(metadata)
    release, revision = metadata["version"].rsplit(".", 1)
    env["TAURI_CONFIG"] = json.dumps({"version": f"{release}+{revision}"})
    npm = shutil.which("npm.cmd", path=env["PATH"])
    if npm is None:
        raise SystemExit("npm is required for the desktop frontend build.")
    subprocess.run([npm, "run", "build:desktop"], cwd=ROOT / "frontend", env=env, check=True)
    subprocess.run(
        [cargo, *cargo_config_args(env), "build", "--release", "--locked", "--target", TARGET],
        cwd=NATIVE, env=env, check=True,
    )

    executable = scratch / "AEiOU.exe"
    shutil.copyfile(Path(env["CARGO_TARGET_DIR"]) / TARGET / "release" / "aeiou.exe", executable)
    if windows_executable_version(executable) != version_parts(metadata["version"]):
        raise ValueError("The version resource does not match the frontend build number.")
    if env.get("AEIOU_RELEASE_REMAP") == "1":
        verify_release_executable_paths(executable, env)
    webview = scratch / "data" / "webview"
    smoke_log = webview.parent / "desktop-smoke.log"
    try:
        subprocess.run([executable, "--smoke-test"], cwd=scratch, check=True, timeout=45)
    except (subprocess.TimeoutExpired, subprocess.CalledProcessError) as exc:
        for log in (scratch / "desktop-startup-error.log", smoke_log):
            if log.is_file():
                print(log.read_text(encoding="utf-8"), end="", file=sys.stderr)
        raise SystemExit("AEiOU did not complete its WebView2 IPC smoke test.") from exc
    expected_commands = ["desktop_status", "desktop_snapshot", "read_device_details", "finish_desktop_smoke"]
    trace = smoke_log.read_text(encoding="utf-8").splitlines() if smoke_log.is_file() else []
    if [entry for entry in trace if entry in expected_commands] != expected_commands:
        raise SystemExit("AEiOU did not report a complete frontend-to-native IPC round trip.")
    if not webview.is_dir() or not any(webview.iterdir()):
        raise SystemExit("AEiOU did not use the expected portable WebView2 directory.")
    print("Verified AEiOU Windows version, WebView2 IPC, and portable profile.", flush=True)
    return executable


def publish_unpacked(executable: Path, metadata: dict) -> None:
    files = [
        ("LICENSE", (ROOT / "LICENSE").read_bytes()),
        ("COPYRIGHT", (ROOT / "COPYRIGHT").read_bytes()),
        ("AEiOU.exe", executable.read_bytes()),
        ("build.json", (json.dumps(metadata, indent=2) + "\n").encode("utf-8")),
    ]
    staged: list[tuple[Path, Path]] = []
    try:
        for filename, data in files:
            with NamedTemporaryFile(dir=UNPACK, prefix=".build-", delete=False) as file:
                staged.append((Path(file.name), UNPACK / filename))
                file.write(data)
        for source, destination in staged:
            source.replace(destination)
    finally:
        for source, _ in staged:
            source.unlink(missing_ok=True)


def validate_package_versions() -> None:
    version = ".".join(map(str, VERSION_BASE))
    cargo = tomllib.loads((NATIVE / "Cargo.toml").read_text(encoding="utf-8"))
    cargo_lock = tomllib.loads((NATIVE / "Cargo.lock").read_text(encoding="utf-8"))
    npm = json.loads((ROOT / "frontend" / "package.json").read_text(encoding="utf-8"))
    npm_lock = json.loads((ROOT / "frontend" / "package-lock.json").read_text(encoding="utf-8"))
    versions = {
        "Cargo.toml": cargo["package"]["version"],
        "Cargo.lock": next(p["version"] for p in cargo_lock["package"] if p["name"] == cargo["package"]["name"]),
        "package.json": npm["version"],
        "package-lock.json": npm_lock["version"],
        "package-lock.json root": npm_lock["packages"][""]["version"],
    }
    mismatches = [f"{name}: {value}" for name, value in versions.items() if value != version]
    if mismatches:
        raise ValueError(f"Expected AEiOU version base {version}; " + ", ".join(mismatches))


def main() -> None:
    if sys.platform != "win32":
        raise SystemExit("This command builds the Windows x64 desktop application.")
    validate_package_versions()
    cargo, env = build_environment()
    WORK.mkdir(exist_ok=True)
    if WORK.resolve() != WORK or UNPACK.resolve() != UNPACK:
        raise SystemExit("Use local AEiOU build directories without filesystem redirects.")
    UNPACK.parent.mkdir(exist_ok=True)
    UNPACK.mkdir(exist_ok=True)
    with closing(sqlite3.connect(WORK / "desktop-build-lock.sqlite3", timeout=0)) as lock:
        try:
            lock.execute("BEGIN EXCLUSIVE")
        except sqlite3.OperationalError as exc:
            raise SystemExit("Could not acquire the AEiOU desktop build lock.") from exc
        minimum = (*VERSION_BASE, 0)
        for directory in (UNPACK, LEGACY_UNPACK):
            previous_exe = directory / "AEiOU.exe"
            if directory.resolve() == directory and previous_exe.is_file():
                minimum = max(minimum, windows_executable_version(previous_exe))
        with closing(open_build_ledger(WORK)) as ledger:
            build_id, version = reserve_version(ledger, WORK / "AEiOU.pyz", minimum)
            metadata = build_metadata(
                version, f"tauri-desktop-{TARGET}",
                ["frontend", "shared", "src-tauri", "scripts", "LICENSE", "COPYRIGHT",
                 "art/icons/AEiOU.ico", "art/icons/AEiOU.png"],
            )
            with TemporaryDirectory(dir=WORK, prefix="AEiOU 便携构建 ", ignore_cleanup_errors=True) as target:
                scratch = Path(target)
                executable = build_and_verify(cargo, env, metadata, scratch)
                metadata["sha256"] = sha256(executable.read_bytes()).hexdigest()
                publish_unpacked(executable, metadata)
                with ledger:
                    ledger.execute(
                        "UPDATE builds SET metadata = ?, sha256 = ? WHERE id = ?",
                        (json.dumps(metadata, sort_keys=True), metadata["sha256"], build_id),
                    )
    print(f"AEiOU {version}: {UNPACK / 'AEiOU.exe'}")


if __name__ == "__main__":
    main()

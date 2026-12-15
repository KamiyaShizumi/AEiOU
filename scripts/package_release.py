# SPDX-License-Identifier: GPL-3.0-or-later

from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile
import json
import re
import shutil
import subprocess
import tempfile

from scripts.build_desktop import NATIVE, TARGET, UNPACK, WORK, build_environment, cargo_config_args, windows_executable_version
from scripts.build_prototype import ROOT, git, version_parts


def license_files(package: Path) -> list[Path]:
    names = ("license", "licence", "copying", "copyright", "notice", "third_party")
    directories = [package, *(p for p in (package / "aws-lc", package / "sqlite3") if p.is_dir())]
    return sorted(
        source for directory in directories for source in directory.iterdir()
        if source.is_file() and source.name.lower().startswith(names)
    )


def third_party_archive(package: ZipFile) -> None:
    cargo, environment = build_environment()
    metadata = json.loads(subprocess.check_output(
        [cargo, *cargo_config_args(environment), "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET],
        cwd=NATIVE, env=environment,
    ))
    lines = [
        "AEiOU third-party attribution",
        "Cargo entries include build dependencies for source reproducibility.",
        "Windows, Apple Mobile Device Service and WebView2 Runtime are provided separately.",
        "",
    ]
    for dependency in sorted(metadata["packages"], key=lambda item: (item["name"], item["version"])):
        if not dependency["source"]:
            continue
        name = f"{dependency['name']}-{dependency['version']}"
        lines.append(f"{name} | {dependency['license'] or dependency.get('license_file')} | {dependency['source']}")
        if dependency.get("repository"):
            lines.append(f"  {dependency['repository']}")
        root = Path(dependency["manifest_path"]).parent
        files = license_files(root)
        if dependency.get("license_file"):
            license_file = (root / dependency["license_file"]).resolve()
            if license_file.is_relative_to(root.resolve()) and license_file.is_file() and license_file not in files:
                files.append(license_file)
        for path in files:
            package.write(path, f"licenses/cargo/{name}/{path.relative_to(root).as_posix()}")

    lines.append("")
    for name in ("react", "react-dom", "scheduler", "@tauri-apps/api"):
        root = ROOT / "frontend" / "node_modules" / name
        dependency = json.loads((root / "package.json").read_text(encoding="utf-8"))
        lines.append(f"{name}-{dependency['version']} | {dependency['license']} | https://www.npmjs.com/package/{name}")
        files = license_files(root)
        if not files:
            raise ValueError(f"No bundled license files for {name}")
        for path in files:
            package.write(path, f"licenses/npm/{name}/{path.name}")
    package.writestr("THIRD-PARTY.txt", "\n".join(lines) + "\n")


def main() -> None:
    manifest_path = UNPACK / "build.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    version = manifest["version"]
    if re.fullmatch(r"\d+\.\d+\.\d+\.\d{3}", version) is None:
        raise ValueError("Invalid AEiOU release version")
    if manifest["git_commit"] != git("rev-parse", "HEAD") or manifest["source_modified"] or git("status", "--porcelain"):
        raise ValueError("The verified build must match a clean Git checkout")
    executable = UNPACK / "AEiOU.exe"
    if manifest["sha256"] != sha256(executable.read_bytes()).hexdigest():
        raise ValueError("AEiOU.exe does not match the build manifest")
    if windows_executable_version(executable) != version_parts(version):
        raise ValueError("AEiOU.exe does not match the release version")
    for filename in ("LICENSE", "COPYRIGHT"):
        if (UNPACK / filename).read_bytes() != (ROOT / filename).read_bytes():
            raise ValueError(f"The package {filename} does not match the verified commit")

    directory = WORK / "release"
    directory.mkdir(exist_ok=True)
    filename = f"AEiOU-{version}-Windows-x64-Unpack.zip"
    with tempfile.TemporaryDirectory(dir=directory) as scratch:
        staged = Path(scratch) / filename
        with ZipFile(staged, "w", ZIP_DEFLATED, compresslevel=6, strict_timestamps=False) as package:
            for path in (executable, manifest_path, UNPACK / "LICENSE", UNPACK / "COPYRIGHT"):
                package.write(path, path.name)
            third_party_archive(package)
        with ZipFile(staged) as package:
            if package.testzip() is not None or manifest["sha256"] != sha256(package.read("AEiOU.exe")).hexdigest():
                raise ValueError("Release archive verification failed")
            if any(name.startswith("data/") for name in package.namelist()):
                raise ValueError("Release archive contains application data")
        checksum = f"{sha256(staged.read_bytes()).hexdigest()}  {filename}\n"
        checksum_file = Path(scratch) / "SHA256SUMS.txt"
        checksum_file.write_text(checksum, encoding="ascii")
        shutil.copyfile(staged, directory / filename)
        shutil.copyfile(checksum_file, directory / checksum_file.name)
    print(f"{directory / filename}\n{checksum.strip()}")


if __name__ == "__main__":
    main()

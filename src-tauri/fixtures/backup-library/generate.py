# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate separate, deterministic synthetic snapshots for the desktop library audit."""

from hashlib import pbkdf2_hmac, sha1
import importlib.util
from pathlib import Path
import plistlib
import sqlite3
import sys
import struct
import zlib

spec = importlib.util.spec_from_file_location("backup_crypto_fixture",
    Path(__file__).resolve().parent.parent / "encrypted-backup" / "generate.py")
codec = importlib.util.module_from_spec(spec)
spec.loader.exec_module(codec)
PADDING_BYTES = 36 * 1024 * 1024 + 29
LARGE_PLAIN = 256 * 1024 * 1024
PLAIN_TEXT = b"Library original after the first two hundred records.\n"
DOC_TEXT = b"First document in the complete manifest.\n"
BROKEN = b"Actual payload differs from the recorded digest.\n"
KEY_PREFIX = (3).to_bytes(4, "little")
FILE_WRAP = KEY_PREFIX + codec.aes_key_wrap(codec.CLASS, codec.FILE_KEY)


def camera_png():
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    header = struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0)
    colors = b"\x00\xff\x40\x20\x20\x70\xff"
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(colors * 2)) + chunk(b"IEND", b"")


def plist_bytes(attrs):
    return plistlib.dumps(attrs, fmt=plistlib.FMT_BINARY)


def record(data, encrypted, original=None):
    original = data if original is None else original
    extras = [sha1(original).digest()]
    info = {"Mode": 0o100644, "Size": len(original), "Digest": plistlib.UID(2)}
    if encrypted:
        info.update(ProtectionClass=3, EncryptionKey=plistlib.UID(3))
        extras.append({"NS.data": FILE_WRAP})
    return plist_bytes({
        "$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": plistlib.UID(1)},
        "$objects": ["$null", info, *extras],
    })


def make_snapshot(root, encrypted):
    root.mkdir()
    (root / "Info.plist").write_bytes(plist_bytes({"Target Identifier": "00000000-0000000000000015"}))
    (root / "Status.plist").write_bytes(plist_bytes({"SnapshotState": "finished"}))
    if encrypted:
        # Existing independent OpenSSL/Python fixture uses the same public test keys.
        (root / "Manifest.plist").write_bytes((codec.ROOT / "Manifest.plist").read_bytes())
        db_path = ":memory:"
    else:
        (root / "Manifest.plist").write_bytes(plist_bytes({"IsEncrypted": False}))
        db_path = root / "Manifest.db"
    with sqlite3.connect(db_path) as db:
        db.execute("CREATE TABLE Files(fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
        def add(domain, name, data, *, broken=False, missing=False, attributes=True, size=None):
            identity = sha1(f"{domain}-{name}".encode()).hexdigest()
            path = root / identity[:2] / identity
            path.parent.mkdir(exist_ok=True)
            metadata = record(data, encrypted) if attributes else None
            db.execute("INSERT INTO Files VALUES(?,?,?,?,?)", (identity, domain, name, 1, metadata))
            if missing:
                return
            if size is not None:
                with path.open("xb") as file:
                    file.truncate(size)
                return
            actual = bytes([data[0] ^ 1]) + data[1:] if broken else data
            path.write_bytes(codec.encrypt(codec.FILE_KEY, actual) if encrypted else actual)

        add("HomeDomain", "Documents/Same.txt", DOC_TEXT)
        add("CameraRollDomain", "Media/DCIM/Fixture/Same.png", camera_png())
        for index in range(401):
            add("AppDomain-synthetic", f"Library/Safe/Entry-{index:03}.dat", f"Other payload {index:03}\n".encode())
        add("AppDomain-synthetic", "Library/Safe/Found-after-200.txt", PLAIN_TEXT)
        add("AppDomain-synthetic", "Library/Nested/Same.txt", b"Another nested name.\n")
        add("AppDomain-synthetic", "Library/Case/Clash.txt", b"First casing.\n")
        add("AppDomain-synthetic", "Library/Case/clash.txt", b"Second casing.\n")
        add("AppDomain-synthetic", "Library/Missing.txt", b"Missing payload exists only in metadata.\n", missing=True)
        add("AppDomain-synthetic", "Library/Broken.txt", BROKEN, broken=True)
        add("AppDomain-synthetic", "Library/../Outside.txt", b"Unsafe path is never exported.\n")
        add("AppDomain-synthetic", "Library/NUL.txt", b"Reserved Windows device name.\n")
        if encrypted:
            add("AppDomain-synthetic", "Library/Big-encrypted.dat", b"x" * PADDING_BYTES)
            add("AppDomain-synthetic", "Library/Unsupported.dat", b"Record has no usable Apple attributes.", attributes=False)
        else:
            add("AppDomain-synthetic", "Library/Big-plain.dat", b"", attributes=False, size=LARGE_PLAIN)
        db.commit()
        if encrypted:
            (root / "Manifest.db").write_bytes(codec.encrypt(codec.MANIFEST_KEY, db.serialize()))

if __name__ == "__main__":
    directory = Path(sys.argv[1]).resolve(strict=True)
    if directory.name != "synthetic-backup-folders":
        raise ValueError("Use the candidate's synthetic backup fixture directory.")
    make_snapshot(directory / "Synthetic-Library-Plain", False)
    make_snapshot(directory / "Synthetic-Library-Encrypted", True)

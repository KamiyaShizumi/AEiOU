# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate two equivalent project-local snapshots for album pagination tests."""
from hashlib import sha1, sha256
from pathlib import Path
import json
import plistlib
import runpy
import sqlite3
import struct
import sys
import zlib

fixtures = Path(__file__).resolve().parents[1]
crypto_dir = fixtures / "encrypted-backup"
crypto = runpy.run_path(str(crypto_dir / "generate.py"))

def plist(value):
    return plistlib.dumps(value, fmt=plistlib.FMT_BINARY)

def png(seed):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    header = struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0)
    pixels = bytes((0, seed, seed ^ 32, 100, 70, 140, 220)) * 2
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b"")

def snapshot(root, encrypted):
    root.mkdir()
    (root / "Info.plist").write_bytes(plist({"Target Identifier": "00000000-0000000000000072"}))
    (root / "Status.plist").write_bytes(plist({"SnapshotState": "finished"}))
    (root / "Manifest.plist").write_bytes((crypto_dir / "Manifest.plist").read_bytes()
        if encrypted else plist({"IsEncrypted": False}))
    manifest = sqlite3.connect(":memory:" if encrypted else root / "Manifest.db")
    manifest.execute("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
    wrapped = (3).to_bytes(4, "little") + crypto["aes_key_wrap"](crypto["CLASS"], crypto["FILE_KEY"])
    def add(logical, data, missing=False):
        identifier = sha1(("CameraRollDomain-" + logical).encode()).hexdigest()
        record = None
        if encrypted and data is not None:
            record = plist({"$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": plistlib.UID(1)},
                "$objects": ["$null", {"Mode": 0o100644, "ProtectionClass": 3, "Size": len(data),
                    "Digest": plistlib.UID(2), "EncryptionKey": plistlib.UID(3)}, sha1(data).digest(), {"NS.data": wrapped}]})
        manifest.execute("INSERT INTO Files VALUES (?, 'CameraRollDomain', ?, 1, ?)", (identifier, logical, record))
        if not missing:
            file = root / identifier[:2] / identifier
            file.parent.mkdir(exist_ok=True)
            file.write_bytes(crypto["encrypt"](crypto["FILE_KEY"], data) if encrypted else data)
    db = sqlite3.connect(":memory:")
    db.executescript("""
        CREATE TABLE ZGENERICALBUM (Z_PK INTEGER PRIMARY KEY,ZTITLE TEXT,ZKIND INTEGER,ZTRASHEDSTATE INTEGER);
        CREATE TABLE ZASSET (Z_PK INTEGER PRIMARY KEY,ZFILENAME TEXT,ZDIRECTORY TEXT,ZKIND INTEGER,ZTRASHEDSTATE INTEGER,ZHIDDEN INTEGER);
        CREATE TABLE Z_28ASSETS (Z_28ALBUMS INTEGER,Z_3ASSETS INTEGER);
        CREATE INDEX rel_album ON Z_28ASSETS(Z_28ALBUMS,Z_3ASSETS);
    """)
    for idx in range(1, 106):
        db.execute("INSERT INTO ZGENERICALBUM VALUES (?, ?, 2, 0)", (idx, f"Album {idx:03}"))
    db.execute("INSERT INTO ZGENERICALBUM VALUES (106,'Trashed Album',2,1)")
    checks = {}
    special = {
        1: ("Shared.png", png(31)), 201: ("Shared.png", png(211)),
        204: ("Tail.jpg", (fixtures / "synthetic-portrait.jpg").read_bytes()),
        205: ("Tail.heic", (fixtures / "synthetic-rotated.heic").read_bytes()),
        206: ("Missing.png", png(206)),
    }
    for idx in range(1, 207):
        folder = "DCIM/101APPLE" if idx == 201 else "DCIM/100APPLE"
        name, data = special.get(idx, (f"Photo-{idx:03}.png", png(idx)))
        db.execute("INSERT INTO ZASSET VALUES (?, ?, ?, 0, 0, 0)", (idx, name, folder))
        db.execute("INSERT INTO Z_28ASSETS VALUES (105, ?)", (idx,))
        add(f"Media/{folder}/{name}", data, missing=idx == 206)
        if idx != 206:
            checks["Shared-2.png" if idx == 201 else name] = sha256(data).hexdigest()
    db.executescript("INSERT INTO Z_28ASSETS VALUES (105,1),(1,1),(1,205);"
        "INSERT INTO ZASSET VALUES (207,'Hidden.png','DCIM/100APPLE',0,0,1),(208,'Trashed.png','DCIM/100APPLE',0,1,0);"
        "INSERT INTO Z_28ASSETS VALUES (105,207),(105,208);")
    db.commit()
    add("Media/PhotoData/Photos.sqlite", db.serialize())
    db.close()
    manifest.commit()
    if encrypted:
        (root / "Manifest.db").write_bytes(crypto["encrypt"](crypto["MANIFEST_KEY"], manifest.serialize()))
    manifest.close()
    return checks

if __name__ == "__main__":
    base = Path(sys.argv[1]).resolve(strict=True)
    if base.name != "synthetic-backup-folders":
        raise ValueError("Expected the candidate-owned synthetic fixture directory")
    plain = snapshot(base / "Albums-Library-Plain", False)
    encrypted = snapshot(base / "Albums-Library-Encrypted", True)
    assert plain == encrypted
    (base.parent / "album-fixture-checks.json").write_text(json.dumps(plain, indent=2), encoding="utf-8")

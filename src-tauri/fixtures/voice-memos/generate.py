# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate local Voice Memos backups containing only synthetic tones."""
from hashlib import sha1, sha256
import json
from pathlib import Path
import plistlib
import runpy
import sqlite3
import struct
import subprocess
import sys

FIXTURES = Path(__file__).resolve().parents[1]
CRYPTO_DIR = FIXTURES / "encrypted-backup"
CRYPTO = runpy.run_path(str(CRYPTO_DIR / "generate.py"))


def plist(value):
    return plistlib.dumps(value, fmt=plistlib.FMT_BINARY)


def tone(base, frequency):
    target = base / f"tone-{frequency}.m4a"
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-n",
                    "-f", "lavfi", "-i", f"sine=frequency={frequency}:sample_rate=44100:duration=4",
                    "-c:a", "aac", "-b:a", "64k", "-movflags", "+faststart", str(target)], check=True)
    return target.read_bytes()


def snapshot(root, encrypted, rows):
    root.mkdir()
    (root / "Info.plist").write_bytes(plist({"Target Identifier": "00000000-0000000000000079"}))
    (root / "Status.plist").write_bytes(plist({"SnapshotState": "finished"}))
    (root / "Manifest.plist").write_bytes((CRYPTO_DIR / "Manifest.plist").read_bytes()
                                        if encrypted else plist({"IsEncrypted": False}))
    wrapped = (3).to_bytes(4, "little") + CRYPTO["aes_key_wrap"](CRYPTO["CLASS"], CRYPTO["FILE_KEY"])
    expected = {}
    with sqlite3.connect(":memory:" if encrypted else root / "Manifest.db") as manifest:
        manifest.execute("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
        for domain, logical, data, state in rows:
            file_id = sha1(f"{domain}-{logical}".encode()).hexdigest()
            record = plist({"$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": plistlib.UID(1)},
                            "$objects": ["$null", {"Mode": 0o100644, "ProtectionClass": 3, "Size": len(data),
                                                   "Digest": plistlib.UID(2), "EncryptionKey": plistlib.UID(3)},
                                         sha1(data).digest(), {"NS.data": wrapped}]})
            manifest.execute("INSERT INTO Files VALUES (?, ?, ?, 1, ?)", (file_id, domain, logical, record))
            if state == "missing":
                continue
            payload = (b"\0" * len(data)) if state == "damaged" else data
            location = root / file_id[:2] / file_id
            location.parent.mkdir(exist_ok=True)
            location.write_bytes(CRYPTO["encrypt"](CRYPTO["FILE_KEY"], payload) if encrypted else payload)
            if state == "audio":
                expected[f"{domain}/{logical}"] = sha256(data).hexdigest()
        manifest.commit()
        if encrypted:
            (root / "Manifest.db").write_bytes(CRYPTO["encrypt"](CRYPTO["MANIFEST_KEY"], manifest.serialize()))
    return expected


if __name__ == "__main__":
    base = Path(sys.argv[1]).resolve(strict=True)
    if base.name != "synthetic-backup-folders" or base.parent.name != "workflow-audit":
        raise ValueError("Expected the candidate-owned synthetic fixture directory")
    first = tone(base.parent, 440)
    second = tone(base.parent, 630)
    pad = 17 * 1024 * 1024
    large = first + struct.pack(">I4s", pad + 8, b"free") + bytes(pad)
    rows = [
        ("MediaDomain", "Media/Recordings/Synthetic Tone.m4a", first, "audio"),
        ("HomeDomain", "Library/Recordings/Synthetic Tone.m4a", second, "audio"),
        ("AppDomain-com.apple.VoiceMemos", "Library/Application Support/com.apple.voicememos/Recordings/Large.m4a", large, "audio"),
        ("MediaDomain", "Media/Recordings/Missing.m4a", first, "missing"),
        ("MediaDomain", "Media/Recordings/Damaged.m4a", first, "damaged"),
        ("HomeDomain", "Documents/Unrelated.m4a", second, "other"),
        ("MediaDomain", "Media/Recordings/Edited.composition/Layer.m4a", second, "other"),
    ]
    plain = snapshot(base / "A-Voice-Plain", False, rows)
    encrypted = snapshot(base / "A-Voice-Encrypted", True, rows)
    assert plain == encrypted
    snapshot(base / "A-Voice-Empty", False, rows[-2:])
    (base.parent / "voice-expected.json").write_text(json.dumps(plain, indent=2), encoding="utf-8")

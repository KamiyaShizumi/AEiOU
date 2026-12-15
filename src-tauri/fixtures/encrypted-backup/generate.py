# SPDX-License-Identifier: GPL-3.0-or-later
"""Build a deterministic synthetic backup with an intentionally public test password."""

from pathlib import Path
from hashlib import pbkdf2_hmac, sha1
import io
import plistlib
import sqlite3

from cryptography.hazmat.primitives import padding
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.keywrap import aes_key_wrap

ROOT = Path(__file__).resolve().parent
PASSWORD = b"AEiOU-only-synthetic"
PLAINTEXT = b"Synthetic AEiOU original.\r\nVerified local export fixture.\r\n"
SALT = bytes(range(20))
DOUBLE_SALT = bytes(range(20, 40))
CLASS = bytes(range(32))
MANIFEST_KEY = bytes(range(32, 64))
FILE_KEY = bytes(range(64, 96))
FILE_ID = "0" * 39 + "1"

def number(x):
    return x.to_bytes(4, "big")

def tlv(tag, value):
    return tag.encode("ascii") + number(len(value)) + value

def encrypt(key, data):
    pad = padding.PKCS7(128).padder()
    encryptor = Cipher(algorithms.AES(key), modes.CBC(b"\0" * 16)).encryptor()
    return encryptor.update(pad.update(data) + pad.finalize()) + encryptor.finalize()

def write_plist(name, data):
    (ROOT / name).write_bytes(plistlib.dumps(data, fmt=plistlib.FMT_BINARY))

if __name__ == "__main__":
    password = pbkdf2_hmac("sha1", pbkdf2_hmac("sha256", PASSWORD, DOUBLE_SALT, 8000, 32), SALT, 4000, 32)
    bag = b"".join(tlv(tag, value) for tag, value in [
        ("VERS", number(5)), ("TYPE", number(1)), ("UUID", b"SYNTHETIC-BAG-ID"),
        ("SALT", SALT), ("ITER", number(4000)), ("DPSL", DOUBLE_SALT), ("DPIC", number(8000)),
        ("UUID", b"CLASS3-SYNTHETIC"), ("CLAS", number(3)), ("WRAP", number(2)), ("KTYP", number(0)),
        ("WPKY", aes_key_wrap(password, CLASS)),
    ])
    class_prefix = (3).to_bytes(4, "little")
    write_plist("Manifest.plist", {
        "IsEncrypted": True, "BackupKeyBag": bag,
        "ManifestKey": class_prefix + aes_key_wrap(CLASS, MANIFEST_KEY),
    })
    write_plist("Status.plist", {"SnapshotState": "finished"})
    write_plist("Info.plist", {"Target Identifier": "00000000-0000000000000007"})
    def record_for(data):
        return plistlib.dumps({
        "$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": plistlib.UID(1)},
        "$objects": ["$null", {
                "Mode": 0o100644, "ProtectionClass": 3, "Size": len(data),
                "Digest": plistlib.UID(3), "EncryptionKey": plistlib.UID(2),
            }, {"NS.data": class_prefix + aes_key_wrap(CLASS, FILE_KEY)}, sha1(data).digest()],
        }, fmt=plistlib.FMT_BINARY)
    record = record_for(PLAINTEXT)
    db = sqlite3.connect(":memory:")
    db.execute("CREATE TABLE Files(fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
    db.executemany("INSERT INTO Files VALUES (?, ?, ?, ?, ?)", [
        (FILE_ID, "HomeDomain", "Documents/Synthetic-Original.txt", 1, record),
        ("0" * 39 + "2", "HomeDomain", "Library/Synthetic-Unrecognized.bin", 1, None),
    ])
    db.commit()
    encrypted = encrypt(MANIFEST_KEY, db.serialize())
    (ROOT / "Manifest.db").write_bytes(encrypted)
    (ROOT / "Damaged.db").write_bytes(encrypted[:-1])
    (ROOT / "payload.bin").write_bytes(encrypt(FILE_KEY, PLAINTEXT))

    camera = b"Synthetic camera original for batch verification.\n"
    db.executemany("INSERT INTO Files VALUES (?, ?, ?, ?, ?)", [
        ("0" * 39 + "3", "CameraRollDomain", "Media/DCIM/100APPLE/Synthetic-Camera.bin", 1, record_for(camera)),
        ("0" * 39 + "4", "HomeDomain", "Documents/Synthetic-Broken.txt", 1, record),
    ])
    db.commit()
    (ROOT / "Batch.db").write_bytes(encrypt(MANIFEST_KEY, db.serialize()))
    (ROOT / "camera.bin").write_bytes(encrypt(FILE_KEY, camera))

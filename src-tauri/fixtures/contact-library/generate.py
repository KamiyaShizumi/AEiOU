# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate two synthetic AddressBook fixtures with the same 107 contacts."""

from hashlib import sha1
from pathlib import Path
import plistlib
import runpy
import sqlite3
import sys

source = Path(__file__).resolve().parent.parent / "encrypted-backup"
crypto = runpy.run_path(str(source / "generate.py"))
logical = "Library/AddressBook/AddressBook.sqlitedb"

def plist(value):
    return plistlib.dumps(value, fmt=plistlib.FMT_BINARY)

def write_snapshot(root, encrypted):
    root.mkdir()
    (root / "Info.plist").write_bytes(plist({"Target Identifier": "00000000-0000000000000071"}))
    (root / "Status.plist").write_bytes(plist({"SnapshotState": "finished"}))
    info = (source / "Manifest.plist").read_bytes() if encrypted else plist({"IsEncrypted": False})
    (root / "Manifest.plist").write_bytes(info)
    with sqlite3.connect(":memory:") as db:
        db.executescript("""
            CREATE TABLE ABPerson (First TEXT, Last TEXT, Organization TEXT);
            CREATE TABLE ABMultiValue (UID INTEGER PRIMARY KEY, record_id INTEGER, property INTEGER, value TEXT);
        """)
        for n in range(1, 108):
            db.execute("INSERT INTO ABPerson VALUES (?,?,?)",
                (f"Contact-{n:03}", "Synthetic", "Demo Studio") if n != 107 else ("", "", ""))
            db.executemany("INSERT INTO ABMultiValue(record_id,property,value) VALUES (?,?,?)", [
                (n, 3, f"+1 (202) 555-{n:04}"),
                (n, 3, f"+1 (303) 555-{n:04}"),
                (n, 4, f"primary-{n:03}@example.invalid"),
                (n, 4, f"secondary-{n:03}@example.invalid"),
            ])
        db.commit()
        contents = db.serialize()
    file_id = sha1(("HomeDomain-" + logical).encode()).hexdigest()
    target = root / file_id[:2] / file_id
    target.parent.mkdir()
    record = None
    if encrypted:
        wrapped = (3).to_bytes(4, "little") + crypto["aes_key_wrap"](crypto["CLASS"], crypto["FILE_KEY"])
        record = plist({
            "$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": plistlib.UID(1)},
            "$objects": ["$null", {"Mode": 0o100644, "ProtectionClass": 3, "Size": len(contents),
                         "Digest": plistlib.UID(2), "EncryptionKey": plistlib.UID(3)},
                         sha1(contents).digest(), {"NS.data": wrapped}],
        })
    target.write_bytes(crypto["encrypt"](crypto["FILE_KEY"], contents) if encrypted else contents)
    with sqlite3.connect(":memory:" if encrypted else root / "Manifest.db") as manifest:
        manifest.execute("CREATE TABLE Files(fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
        manifest.execute("INSERT INTO Files VALUES (?, 'HomeDomain', ?, 1, ?)", (file_id, logical, record))
        manifest.commit()
        if encrypted:
            (root / "Manifest.db").write_bytes(crypto["encrypt"](crypto["MANIFEST_KEY"], manifest.serialize()))

if __name__ == "__main__":
    destination = Path(sys.argv[1]).resolve(strict=True)
    if destination.name != "synthetic-backup-folders":
        raise ValueError("Use the candidate-owned synthetic fixture directory.")
    write_snapshot(destination / "Contacts-Library-Plain", False)
    write_snapshot(destination / "Contacts-Library-Encrypted", True)

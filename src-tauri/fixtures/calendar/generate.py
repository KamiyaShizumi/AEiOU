# SPDX-License-Identifier: GPL-3.0-or-later
"""Build equivalent plain and encrypted snapshots with invented calendar events."""
from datetime import datetime, timezone
from hashlib import sha1
from pathlib import Path
import plistlib
import runpy
import sqlite3
import sys

FIXTURES = Path(__file__).resolve().parents[1]
CRYPTO_DIR = FIXTURES / "encrypted-backup"
CRYPTO = runpy.run_path(str(CRYPTO_DIR / "generate.py"))
DOMAIN = "HomeDomain"
LOGICAL = "Library/Calendar/Calendar.sqlitedb"
EPOCH = datetime(2001, 1, 1, tzinfo=timezone.utc)


def dt(value):
    return (datetime.fromisoformat(value).replace(tzinfo=timezone.utc) - EPOCH).total_seconds()


def plist(value):
    return plistlib.dumps(value, fmt=plistlib.FMT_BINARY)


def calendar_database(path):
    with sqlite3.connect(path) as database:
        assert database.execute("PRAGMA journal_mode=WAL").fetchone()[0] == "wal"
        database.executescript("""
            CREATE TABLE Calendar (title TEXT, external_id TEXT);
            CREATE TABLE CalendarItem (calendar_id INTEGER, summary TEXT, description TEXT,
                start_date REAL, end_date REAL, all_day INTEGER, start_tz TEXT, end_tz TEXT,
                calendar_scale TEXT, has_recurrences INTEGER, orig_item_id INTEGER, UUID TEXT, organizer_id INTEGER);
            CREATE TABLE Recurrence (owner_id INTEGER, frequency INTEGER, interval INTEGER, count INTEGER,
                end_date REAL, specifier TEXT, week_start INTEGER);
            CREATE TABLE ExceptionDate (owner_id INTEGER, date REAL);
            CREATE TABLE Store (name TEXT);
            CREATE TABLE Participant (email TEXT);
            INSERT INTO Store VALUES ('account-must-stay-private@example.invalid');
            INSERT INTO Participant VALUES ('attendee-must-stay-private@example.invalid');
            INSERT INTO Calendar VALUES ('工作日历', 'account-must-stay-private@example.invalid'),
                ('个人日历', 'private-calendar-identifier');
        """)
        rows = [
            ("普通会议", 1, "2026-03-04T16:00", "2026-03-04T16:30", "UTC", 0, 0, 0, None),
            ("全天活动", 2, "2026-03-06", "2026-03-09", "_float", 1, 0, 0, None),
            ("纽约时区", 1, "2026-03-08T06:30", "2026-03-08T07:30", "America/New_York", 0, 0, 0, None),
            ("每周会议", 1, "2026-03-02T09:00", "2026-03-02T10:00", "Etc/UTC", 0, 1, 0, None),
            ("全天重复", 2, "2026-03-10", "2026-03-11", "_float", 1, 1, 0, None),
            ("复杂重复", 1, "2026-03-11T09:00", "2026-03-11T10:00", "UTC", 0, 1, 0, None),
            ("浮动事件", 2, "2026-03-11T09:00", "2026-03-11T10:00", "_float", 0, 0, 0, None),
            ("本地时区重复", 1, "2026-03-08T13:00", "2026-03-08T14:00", "America/New_York", 0, 1, 0, None),
            ("含改期系列", 1, "2026-03-02T12:00", "2026-03-02T13:00", "UTC", 0, 1, 0, None),
            ("单次改期", 1, "2026-03-10T12:00", "2026-03-10T13:00", "UTC", 0, 0, 9, None),
            ("非普通日期", 2, "2026-02-01", "2026-02-02", "_float", 1, 0, 0, "gregorian"),
        ]
        for name, calendar, start, end, zone, all_day, repeat, origin, scale in rows:
            notice = ("行程,部件;C:\\音频\r\nBEGIN:VALARM\r\n" + "日历 проверка 😊 " * 8) if name == "普通会议" else ""
            database.execute("INSERT INTO CalendarItem VALUES (?,?,?,?,?,?,?,?,?,?,?, ?,1)",
                (calendar, name, notice, dt(start), dt(end), all_day, zone, zone, scale, repeat, origin,
                 "source-event-identifier-must-stay-private"))
        database.executemany("INSERT INTO Recurrence VALUES (?,?,?,?,?,?,1)", [
            (4, 2, 1, 4, None, None),
            (5, 1, 1, 0, dt("2026-03-12"), None),
            (6, 3, 1, 0, None, "D=+1SU;O=10"),
            (8, 2, 1, 4, None, None),
            (9, 2, 1, 4, None, None),
        ])
        database.execute("INSERT INTO ExceptionDate VALUES (4,?)", (dt("2026-03-09T09:00"),))
        database.commit()
        assert database.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone()[0] == 0
    database.close()
    assert not path.with_name(path.name + "-wal").exists()
    data = path.read_bytes()
    assert data[18:20] == b"\x02\x02"
    return data


def snapshot(root, encrypted, calendar, sidecar=False):
    root.mkdir()
    (root / "Info.plist").write_bytes(plist({"Target Identifier": "00000000-0000000000000084"}))
    (root / "Status.plist").write_bytes(plist({"SnapshotState": "finished"}))
    (root / "Manifest.plist").write_bytes((CRYPTO_DIR / "Manifest.plist").read_bytes()
                                         if encrypted else plist({"IsEncrypted": False}))
    wrapped = (3).to_bytes(4, "little") + CRYPTO["aes_key_wrap"](CRYPTO["CLASS"], CRYPTO["FILE_KEY"])
    with sqlite3.connect(":memory:" if encrypted else root / "Manifest.db") as manifest:
        manifest.execute("CREATE TABLE Files (fileID TEXT, domain TEXT, relativePath TEXT, flags INTEGER, file BLOB)")
        for logical, data in [(LOGICAL, calendar)] + ([(LOGICAL + "-wal", b"synthetic sidecar")] if sidecar else []):
            if data is None:
                continue
            file_id = sha1(f"{DOMAIN}-{logical}".encode()).hexdigest()
            record = plist({"$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": plistlib.UID(1)},
                            "$objects": ["$null", {"Mode": 0o100644, "ProtectionClass": 3, "Size": len(data),
                                                  "Digest": plistlib.UID(2), "EncryptionKey": plistlib.UID(3)},
                                        sha1(data).digest(), {"NS.data": wrapped}]})
            manifest.execute("INSERT INTO Files VALUES (?, ?, ?, 1, ?)", (file_id, DOMAIN, logical, record))
            target = root / file_id[:2] / file_id
            target.parent.mkdir(exist_ok=True)
            target.write_bytes(CRYPTO["encrypt"](CRYPTO["FILE_KEY"], data) if encrypted else data)
        manifest.commit()
        if encrypted:
            (root / "Manifest.db").write_bytes(CRYPTO["encrypt"](CRYPTO["MANIFEST_KEY"], manifest.serialize()))


if __name__ == "__main__":
    base = Path(sys.argv[1]).resolve(strict=True)
    if base.name != "synthetic-backup-folders" or base.parent.name != "workflow-audit":
        raise ValueError("Expected the candidate-owned synthetic fixture directory")
    data = calendar_database(base.parent / "SyntheticCalendar.sqlitedb")
    snapshot(base / "A-Calendar-Plain", False, data)
    snapshot(base / "A-Calendar-Encrypted", True, data)
    snapshot(base / "A-Calendar-Missing", False, None)
    snapshot(base / "A-Calendar-WAL", True, data, sidecar=True)

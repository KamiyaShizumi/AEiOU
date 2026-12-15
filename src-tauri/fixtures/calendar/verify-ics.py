# SPDX-License-Identifier: GPL-3.0-or-later
"""Independent RFC 5545 checks for the calendar desktop fixtures."""
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo
import json
import re
import sys

from dateutil.rrule import rrulestr


def parse(path):
    data = path.read_bytes()
    assert data.endswith(b"\r\n") and b"\n" not in data.replace(b"\r\n", b"")
    physical = data.split(b"\r\n")[:-1]
    assert all(0 < len(line) <= 75 for line in physical)
    lines = []
    for line in physical:
        content = line.decode("utf-8")
        if content.startswith((" ", "\t")):
            assert lines
            lines[-1] += content[1:]
        else:
            lines.append(content)
    assert lines[0] == "BEGIN:VCALENDAR" and lines[-1] == "END:VCALENDAR"
    assert lines.count("VERSION:2.0") == 1
    events = []
    event = None
    for line in lines[1:-1]:
        key, value = line.split(":", 1)
        if key == "BEGIN":
            assert value == "VEVENT" and event is None
            event = {}
        elif key == "END":
            assert value == "VEVENT" and event is not None
            events.append(event)
            event = None
        elif event is not None:
            assert key not in event or key in {"EXDATE", "EXDATE;VALUE=DATE"}
            event.setdefault(key, []).append(value)
    assert event is None
    assert not re.search(br"(?im)^(ATTENDEE|ORGANIZER|ATTACH|URL|RECURRENCE-ID)[:;]", data)
    for private in [b"account-must-stay-private", b"private-calendar-identifier", b"source-event-identifier",
                    b"attendee-must-stay-private"]:
        assert private not in data
    for entry in events:
        assert re.fullmatch(r"[0-9a-f-]{36}@aeiou\.invalid", one(entry, "UID"))
        assert as_utc(one(entry, "DTSTAMP")).tzinfo == timezone.utc
    assert len({one(event, "UID") for event in events}) == len(events)
    return {unescape(one(event, "SUMMARY")): event for event in events}


def one(event, key):
    [value] = event[key]
    return value


def unescape(value):
    return re.sub(r"\\([nN,;\\])", lambda m: "\n" if m[1].lower() == "n" else m[1], value)


def as_utc(value):
    return datetime.strptime(value, "%Y%m%dT%H%M%SZ").replace(tzinfo=timezone.utc)


def as_date(value):
    return datetime.strptime(value, "%Y%m%d").date()


def check_zone(event):
    start = as_utc(one(event, "DTSTART"))
    end = as_utc(one(event, "DTEND"))
    source = ZoneInfo(one(event, "X-AEIOU-START-TZID"))
    end_source = ZoneInfo(one(event, "X-AEIOU-END-TZID"))
    local = start.astimezone(source)
    local_end = end.astimezone(end_source)
    assert (local.hour, local.minute, local.utcoffset()) == (1, 30, timedelta(hours=-5))
    assert (local_end.hour, local_end.minute, local_end.utcoffset()) == (3, 30, timedelta(hours=-4))
    assert end - start == timedelta(hours=1)
    return [local.isoformat(), local_end.isoformat()]


def validate(single, batch):
    one_event = parse(single)
    assert list(one_event) == ["纽约时区"]
    zone = check_zone(one_event["纽约时区"])
    events = parse(batch)
    assert set(events) == {"普通会议", "全天活动", "纽约时区", "每周会议", "全天重复"}
    assert check_zone(events["纽约时区"]) == zone
    description = unescape(one(events["普通会议"], "DESCRIPTION"))
    assert description == "行程,部件;C:\\音频\nBEGIN:VALARM\n" + ("日历 проверка 😊 " * 8).rstrip()
    assert as_utc(one(events["普通会议"], "DTSTART")) == datetime(2026, 3, 4, 16, tzinfo=timezone.utc)

    all_day = events["全天活动"]
    first, exclusive_end = (as_date(one(all_day, key)) for key in ["DTSTART;VALUE=DATE", "DTEND;VALUE=DATE"])
    assert (first, exclusive_end) == (date(2026, 3, 6), date(2026, 3, 9))

    weekly = events["每周会议"]
    weekly_rule = rrulestr(one(weekly, "RRULE"), dtstart=as_utc(one(weekly, "DTSTART")))
    excluded = set(map(as_utc, weekly["EXDATE"]))
    remaining = [occurrence.date() for occurrence in weekly_rule if occurrence not in excluded]
    assert remaining == [date(2026, 3, day) for day in [2, 16, 23]]

    daily = events["全天重复"]
    daily_rule = rrulestr(one(daily, "RRULE"),
                         dtstart=datetime.strptime(one(daily, "DTSTART;VALUE=DATE"), "%Y%m%d"))
    assert [occurrence.date() for occurrence in daily_rule] == [date(2026, 3, day) for day in [10, 11, 12]]
    return {"singleEvents": 1, "batchEvents": 5, "sourceTimeZoneOffsets": zone,
            "allDayExclusiveEnd": exclusive_end.isoformat(),
            "weeklyDatesExcludingException": [day.isoformat() for day in remaining],
            "unicodeAndEscaping": True, "privateFieldsAbsent": True}


if __name__ == "__main__":
    print(json.dumps(validate(Path(sys.argv[1]), Path(sys.argv[2]))))

// SPDX-License-Identifier: GPL-3.0-or-later

use jiff::{Timestamp, civil::{Date, Time}, tz::TimeZone};
use uuid::Uuid;

const APPLE_EPOCH_SECONDS: i64 = 978_307_200;

pub(super) fn timestamp(cocoa: f64) -> Option<Timestamp> {
    let seconds = cocoa + APPLE_EPOCH_SECONDS as f64;
    if !seconds.is_finite() { return None; }
    // Calendar dates outside the supported civil range include EventKit sentinel values.
    let time = Timestamp::from_second(seconds.floor() as i64).ok()?;
    (time.to_zoned(TimeZone::UTC).date().year() >= 1900).then_some(time)
}

pub(super) fn is_utc(name: &str) -> bool {
    matches!(name, "UTC" | "Etc/UTC" | "GMT" | "Etc/GMT")
}

pub(super) struct Span {
    pub start: Timestamp,
    pub end: Timestamp,
    pub all_day: bool,
    pub start_zone: Option<String>,
    pub end_zone: Option<String>,
    pub first_day: Date,
    pub last_day: Date,
    pub display_start: String,
    pub display_end: String,
}

impl Span {
    pub(super) fn read(start: f64, end: f64, all_day: bool, start_zone: Option<&str>, end_zone: Option<&str>) -> Option<Self> {
        let start = timestamp(start)?;
        let end = timestamp(end)?;
        if end < start { return None; }
        let (from, to) = if all_day {
            // A date-only event is supported when the stored boundaries are unambiguous UTC midnights.
            let valid = |zone: Option<&str>| zone.is_none_or(|z| z.is_empty() || z == "_float" || is_utc(z));
            if !valid(start_zone) || !valid(end_zone) || end == start { return None; }
            let (from, to) = (start.to_zoned(TimeZone::UTC), end.to_zoned(TimeZone::UTC));
            if from.time() != Time::MIN || to.time() != Time::MIN { return None; }
            (from, to)
        } else {
            let from_zone = start_zone.filter(|name| valid_zone(name))?;
            let to_zone = end_zone.filter(|name| valid_zone(name))?;
            (start.to_zoned(TimeZone::get(from_zone).ok()?), end.to_zoned(TimeZone::get(to_zone).ok()?))
        };
        let first_day = from.date();
        let last_day = if to.time() == Time::MIN && end > start { to.date().yesterday().ok()? } else { to.date() }.max(first_day);
        let (display_start, display_end) = if all_day {
            (from.date().to_string(), to.date().to_string())
        } else {
            (from.strftime("%Y-%m-%d %H:%M:%S %:z").to_string(), to.strftime("%Y-%m-%d %H:%M:%S %:z").to_string())
        };
        Some(Self {
            start, end, all_day, first_day, last_day, display_start, display_end,
            start_zone: start_zone.filter(|_| !all_day).map(str::to_owned),
            end_zone: end_zone.filter(|_| !all_day).map(str::to_owned),
        })
    }

    pub(super) fn stable_recurrence_zone(&self) -> bool {
        self.all_day || (self.start_zone.as_deref().is_some_and(is_utc) && self.end_zone.as_deref().is_some_and(is_utc))
    }

    pub(super) fn stamp(&self, value: Timestamp) -> String {
        if self.all_day { value.to_zoned(TimeZone::UTC).date().strftime("%Y%m%d").to_string() }
        else { utc_stamp(value) }
    }

    pub(super) fn valid_rule_date(&self, value: Timestamp) -> bool {
        value >= self.start && (!self.all_day || value.to_zoned(TimeZone::UTC).time() == Time::MIN)
    }
}

fn valid_zone(name: &str) -> bool {
    is_utc(name) || (!name.starts_with('/') && name.contains('/') && name.len() <= 100
        && name.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'_' | b'-' | b'+')))
}

fn utc_stamp(time: Timestamp) -> String {
    time.strftime("%Y%m%dT%H%M%SZ").to_string()
}

fn line(output: &mut String, content: &str) {
    let mut column = 0;
    for ch in content.chars() {
        let width = ch.len_utf8();
        if column + width > 75 {
            output.push_str("\r\n ");
            column = 1;
        }
        output.push(ch);
        column += width;
    }
    output.push_str("\r\n");
}

fn text(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n").replace('\\', "\\\\")
        .replace('\n', "\\n").replace(',', "\\,").replace(';', "\\;")
}

pub(super) struct IcsEvent {
    pub summary: String,
    pub description: String,
    pub span: Span,
    pub rule: Option<String>,
    pub exceptions: Vec<Timestamp>,
}

pub(super) fn render(events: &[IcsEvent], now: Timestamp) -> String {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//AEiOU//Backup Calendar//EN\r\nCALSCALE:GREGORIAN\r\n");
    let dtstamp = utc_stamp(now);
    for event in events {
        let span = &event.span;
        let suffix = if span.all_day { ";VALUE=DATE" } else { "" };
        line(&mut out, "BEGIN:VEVENT");
        line(&mut out, &format!("UID:{}@aeiou.invalid", Uuid::new_v4()));
        line(&mut out, &format!("DTSTAMP:{dtstamp}"));
        line(&mut out, &format!("DTSTART{suffix}:{}", span.stamp(span.start)));
        if span.end > span.start { line(&mut out, &format!("DTEND{suffix}:{}", span.stamp(span.end))); }
        if !event.summary.is_empty() { line(&mut out, &format!("SUMMARY:{}", text(&event.summary))); }
        if !event.description.is_empty() { line(&mut out, &format!("DESCRIPTION:{}", text(&event.description))); }
        if let Some(zone) = span.start_zone.as_deref().filter(|zone| !is_utc(zone)) {
            line(&mut out, &format!("X-AEIOU-START-TZID:{zone}"));
        }
        if let Some(zone) = span.end_zone.as_deref().filter(|zone| !is_utc(zone)) {
            line(&mut out, &format!("X-AEIOU-END-TZID:{zone}"));
        }
        if let Some(rule) = &event.rule { line(&mut out, &format!("RRULE:{rule}")); }
        for stamp in &event.exceptions {
            line(&mut out, &format!("EXDATE{suffix}:{}", span.stamp(*stamp)));
        }
        line(&mut out, "END:VEVENT");
    }
    line(&mut out, "END:VCALENDAR");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_exclusive_midnight_and_declines_floating_time() {
        let all_day = Span::read(0.0, 86400.0, true, Some("_float"), Some("_float")).unwrap();
        assert_eq!(all_day.first_day, all_day.last_day);
        assert_eq!(all_day.stamp(all_day.end), "20010102");
        assert!(Span::read(0.0, 86399.0, true, None, None).is_none());
        assert!(Span::read(100.0, 200.0, false, Some("_float"), Some("_float")).is_none());
        assert!(Span::read(100.0, 200.0, false, Some("UTC"), None).is_none());
    }

    #[test]
    fn folds_by_octets_without_splitting_utf8() {
        let unfolded = format!("SUMMARY:{}", "日历😊".repeat(30));
        let mut output = String::new();
        line(&mut output, &unfolded);
        assert!(output.split("\r\n").all(|part| part.len() <= 75));
        assert_eq!(output.replace("\r\n ", ""), format!("{unfolded}\r\n"));
    }
}

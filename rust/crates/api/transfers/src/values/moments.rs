/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.147704
+ Revised: 	2026/12/28 04:21:23.831597
*/

//! Moments, in the forms Python's `fromisoformat` reads.

use chrono::{DateTime, FixedOffset, NaiveDateTime, NaiveTime, TimeZone, Utc};
use renar_model_library::{is_ahead, iso_date};
use serde_json::Value;

use super::Row;

/// Two digits at the start of a text, and the rest.
fn two(text: &str) -> Option<(u32, &str)> {
    let (digits, rest) = text.split_at_checked(2)?;
    let is_digits = digits.bytes().all(|byte| byte.is_ascii_digit());
    Some((digits.parse().ok().filter(|_| is_digits)?, rest))
}

/// Hours, with minutes and seconds if they are there, `12:34:56` or `123456`, and what follows.
fn clock(text: &str) -> Option<([u32; 3], &str)> {
    let (hours, mut rest) = two(text)?;
    let mut parts = [hours, 0, 0];
    let has_colons = rest.starts_with(':');
    for part in &mut parts[1..] {
        let next = if has_colons {
            rest.strip_prefix(':')
        } else {
            Some(rest).filter(|rest| rest.starts_with(|letter: char| letter.is_ascii_digit()))
        };
        let Some(next) = next else { break };
        (*part, rest) = two(next)?;
    }
    Some((parts, rest))
}

/// The digits after a point or a comma, in millionths; more than six are cut.
fn fraction(text: &str) -> Option<(u32, &str)> {
    let Some(rest) = text.strip_prefix(['.', ',']) else {
        return Some((0, text));
    };
    let end = rest
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(rest.len());
    let digits: String = rest[..end]
        .chars()
        .chain("000000".chars())
        .take(6)
        .collect();
    Some((digits.parse().ok().filter(|_| end > 0)?, &rest[end..]))
}

/// How far a clock is from UTC: `Z`, `+01:00`, `-0330`.
fn zone(text: &str) -> Option<FixedOffset> {
    if text == "Z" {
        return FixedOffset::east_opt(0);
    }
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+')?),
    };
    let ([hours, minutes, seconds], rest) = clock(rest)?;
    let is_sound = rest.is_empty() && minutes < 60 && seconds < 60;
    let east = i32::try_from(hours * 3600 + minutes * 60 + seconds).ok()?;
    FixedOffset::east_opt(sign * east).filter(|_| is_sound)
}

/// A moment in ISO 8601, in the forms Python's `fromisoformat` reads. One without a zone is in
/// UTC.
fn iso_moment(text: &str) -> Option<DateTime<Utc>> {
    let ends = [10, 8, 7].into_iter().filter(|end| *end <= text.len());
    let (day, rest) = ends
        .filter_map(|end| text.split_at_checked(end))
        .find_map(|(day, rest)| Some((iso_date(day)?, rest)))?;
    let mut letters = rest.chars();
    if letters.next().is_none() {
        return Some(day.and_time(NaiveTime::MIN).and_utc());
    }
    let ([hours, minutes, seconds], rest) = clock(letters.as_str())?;
    let (micros, rest) = fraction(rest)?;
    let time = NaiveTime::from_hms_micro_opt(hours, minutes, seconds, micros)?;
    let moment = NaiveDateTime::new(day, time);
    if rest.is_empty() {
        return Some(moment.and_utc());
    }
    let there = zone(rest)?.from_local_datetime(&moment).single()?;
    // Python's calendar ends with the year 9999 and begins with the year 1.
    let moment = there.with_timezone(&Utc);
    let years = 1..=9999;
    years
        .contains(&chrono::Datelike::year(&moment))
        .then_some(moment)
}

/// A date in a file.
fn moment(value: Option<&Value>) -> Option<DateTime<Utc>> {
    iso_moment(value?.as_str()?)
}

/// The date of a watch or a status: none for one still to come, further off than the app takes from
/// a clock that is ahead.
pub fn happened(value: Option<&Value>) -> Option<DateTime<Utc>> {
    moment(value).filter(|at| !is_ahead(*at, Utc::now()))
}

/// The date of something that has happened: none for one still to come.
pub fn past(value: Option<&Value>) -> Option<DateTime<Utc>> {
    moment(value).filter(|at| *at <= Utc::now())
}

/// When a row was made and when it was last changed.
pub fn written(row: &Row) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    let made = past(row.get("created_at"));
    (made, past(row.get("updated_at")).or(made))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::moment;

    #[test]
    fn a_moment_is_read_as_python_reads_it() {
        let read = |text: &str| moment(Some(&json!(text))).map(|at| at.to_rfc3339());
        for (text, at) in [
            ("2026-01-02T03:04:05+00:00", "2026-01-02T03:04:05+00:00"),
            ("2026-01-02T03:04:05Z", "2026-01-02T03:04:05+00:00"),
            ("2026-01-02T03:04:05", "2026-01-02T03:04:05+00:00"),
            ("2026-01-02 03:04", "2026-01-02T03:04:00+00:00"),
            ("2026-01-02", "2026-01-02T00:00:00+00:00"),
            ("20260102T030405", "2026-01-02T03:04:05+00:00"),
            ("2026-W01-5T03", "2026-01-02T03:00:00+00:00"),
            (
                "2026-01-02T03:04:05.5+02:00",
                "2026-01-02T01:04:05.500+00:00",
            ),
            (
                "2026-01-02T03:04:05,1234567-0330",
                "2026-01-02T06:34:05.123456+00:00",
            ),
        ] {
            assert_eq!(read(text).as_deref(), Some(at), "{text}");
        }
        for text in [
            "",
            "yesterday",
            "2026-13-02",
            "2026-01-02T",
            "2026-01-02T25:00",
            "2026-01-02T03:04:05.",
            "2026-01-02T03:04:05+25:00",
            "2026-01-02T03:04:05 UTC",
            "0001-01-01T00:00:00+01:00",
            "9999-12-31T23:59:59-01:00",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(moment(Some(&json!(1_767_322_800))), None);
    }
}

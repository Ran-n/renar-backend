/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.250426
+ Revised: 	2026/12/25 18:37:36.250426
*/

//! A moment as Python's `datetime.fromisoformat` reads it, which takes many more forms than the
//! panel's own page sends. One without an offset is UTC.

use chrono::{DateTime, Datelike, Days, NaiveTime, TimeDelta, Utc};
use renar_model_library::iso_date;

/// A clock's hours, minutes, seconds and millionths of one.
type Clock = [u32; 4];

/// Where the date ends. A date of the week may lack its day, and then what follows decides.
fn date_end(text: &[u8]) -> usize {
    let is_digit = |at: usize| text.get(at).is_some_and(u8::is_ascii_digit);
    match (text.get(4), text.get(5), text.get(8)) {
        _ if text.len() == 7 => 7,
        (Some(b'-'), Some(b'W'), Some(b'-')) if !is_digit(10) => 10,
        (Some(b'-'), Some(b'W'), _) => 8,
        (Some(b'-'), ..) => 10,
        (Some(b'W'), ..) => {
            let digits = (7..text.len()).take_while(|at| is_digit(*at)).count();
            match 7 + digits {
                end if end < 9 => end,
                end if end % 2 == 0 => 7,
                _ => 8,
            }
        }
        _ => 8,
    }
}

fn two_digits(part: &[u8]) -> Option<u32> {
    match part {
        [tens @ b'0'..=b'9', ones @ b'0'..=b'9'] => {
            Some(u32::from(tens - b'0') * 10 + u32::from(ones - b'0'))
        }
        _ => None,
    }
}

/// The millionths that a fraction's digits say; the ones past the sixth are left out.
fn millionths(digits: &str) -> Option<u32> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    format!("{digits:0<6}").get(..6)?.parse().ok()
}

/// `HH`, `HH:MM`, `HH:MM:SS` or that with a fraction, with all its colons or without any.
fn clock(text: &str) -> Option<Clock> {
    let (whole, fraction) = match text.split_once(['.', ',']) {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let parts: Vec<&[u8]> = if whole.contains(':') {
        whole.split(':').map(str::as_bytes).collect()
    } else {
        whole.as_bytes().chunks(2).collect()
    };
    let mut read: Clock = [0; 4];
    if parts.is_empty() || parts.len() > 3 || (fraction.is_some() && parts.len() < 3) {
        return None;
    }
    for (place, part) in read.iter_mut().zip(&parts) {
        *place = two_digits(part)?;
    }
    if let Some(fraction) = fraction {
        read[3] = millionths(fraction)?;
    }
    Some(read)
}

fn since_midnight([hours, minutes, seconds, millionths]: Clock) -> TimeDelta {
    let seconds = (hours * 60 + minutes) * 60 + seconds;
    TimeDelta::seconds(seconds.into()) + TimeDelta::microseconds(millionths.into())
}

/// How far a clock is ahead of UTC.
fn offset(zone: &str) -> Option<TimeDelta> {
    if zone == "Z" {
        return Some(TimeDelta::zero());
    }
    let ahead = since_midnight(clock(zone.get(1..)?)?);
    let is_sound = !zone.starts_with('Z') && ahead < TimeDelta::days(1);
    is_sound.then(|| if zone.starts_with('-') { -ahead } else { ahead })
}

/// The time of the day, and the days that midnight written as 24:00 adds.
fn time(read: Clock) -> Option<(NaiveTime, Days)> {
    let [hours, minutes, seconds, millionths] = read;
    if read == [24, 0, 0, 0] {
        return Some((NaiveTime::MIN, Days::new(1)));
    }
    let time = NaiveTime::from_hms_micro_opt(hours, minutes, seconds, millionths);
    // Python knows no leap second.
    time.map(|time| (time, Days::new(0)))
}

/// The moment a text names, if it is one.
pub fn moment(text: &str) -> Option<DateTime<Utc>> {
    let end = date_end(text.as_bytes()).min(text.len());
    let (date, rest) = text.split_at_checked(end)?;
    let date = iso_date(date)?;
    let mut rest = rest.chars();
    // Any one letter is between the two.
    if rest.next().is_none() {
        return Some(date.and_time(NaiveTime::MIN).and_utc());
    }
    let rest = rest.as_str();
    let zone = rest.find(['+', '-', 'Z']).unwrap_or(rest.len());
    let (clocked, zone) = rest.split_at(zone);
    let (time, more) = time(clock(clocked)?)?;
    let ahead = if zone.is_empty() {
        TimeDelta::zero()
    } else {
        offset(zone)?
    };
    let local = date.checked_add_days(more)?.and_time(time).and_utc();
    let is_year = |at: &DateTime<Utc>| (1..=9999).contains(&at.year());
    Some(local)
        .filter(is_year)?
        .checked_sub_signed(ahead)
        .filter(is_year)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Python 3.14 answers.
    #[test]
    fn a_moment_is_read_in_every_form_python_reads() {
        for (text, expected) in [
            ("2026-01-02", "2026-01-02T00:00:00"),
            ("20260102", "2026-01-02T00:00:00"),
            ("2026-W01-1", "2025-12-29T00:00:00"),
            ("2026W01", "2025-12-29T00:00:00"),
            ("2026-01-02 03", "2026-01-02T03:00:00"),
            ("2026-01-02T0304", "2026-01-02T03:04:00"),
            ("2026-01-02T030405", "2026-01-02T03:04:05"),
            ("2026-01-02T03:04:05,123", "2026-01-02T03:04:05.123"),
            ("2026-01-02T03:04:05.1234567", "2026-01-02T03:04:05.123456"),
            ("2026-01-02T03:04:05Z", "2026-01-02T03:04:05"),
            ("2026-01-02T03Z", "2026-01-02T03:00:00"),
            ("2026-01-02T03:04+02:00", "2026-01-02T01:04:00"),
            ("2026-01-02T03:04+0200", "2026-01-02T01:04:00"),
            ("2026-01-02T03:04+02", "2026-01-02T01:04:00"),
            ("2026-01-02T03:04-02:30:15.5", "2026-01-02T05:34:15.500"),
            ("2026-01-02T03:04+23:59", "2026-01-01T03:05:00"),
            ("2026-01-02T03:04+02:99", "2026-01-01T23:25:00"),
            ("2026-12-31T24:00:00", "2027-01-01T00:00:00"),
            ("2026-01-02é03:04", "2026-01-02T03:04:00"),
            ("2026-W01T03:04", "2025-12-29T03:04:00"),
            ("2026W0110304", "2025-12-29T03:04:00"),
            ("2026W01103", "2025-12-29T03:00:00"),
            ("2026W011T03", "2025-12-29T03:00:00"),
            ("20260102T0304Z", "2026-01-02T03:04:00"),
            ("2026-W01-13:04", "2025-12-29T13:04:00"),
            ("2026-01-02T03:04:05-00:00", "2026-01-02T03:04:05"),
            ("2026-W53-7", "2027-01-03T00:00:00"),
            (
                "2026-01-02T03:04:05.123456789+02:00",
                "2026-01-02T01:04:05.123456",
            ),
        ] {
            let read = moment(text).map(|at| at.format("%Y-%m-%dT%H:%M:%S%.f").to_string());
            assert_eq!(read.as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn what_python_refuses_is_refused() {
        for text in [
            "2026-01-02T",
            "2026-01-02T03:04:05.",
            "2026-01-02T03:04:05z",
            "2026-01-02T03:04+24:00",
            "2026-01-02T24:01",
            "2026-01-02T25:00",
            "2026-01-02T03:60",
            "2026-01-02T03:04:60",
            "2026-01-0203:04",
            " 2026-01-02",
            "2026-01-02T03:04 ",
            "2026-01-02T3:04",
            "2026-01-02T03:04:5",
            "2026-01-02T03:0405",
            "2026-01-02T0304:05",
            "202601020304",
            "2026-01-02T03:04+",
            "2026-01-02TZ",
            "2026-01-02T+02:00",
            "9999-12-31T23:59-01:00",
            "0001-01-01T00:00+01:00",
            "9999-12-31T24:00",
            "2026-02-30",
            "2026",
            "2026-01",
            "2026-01-02T03.5",
            "2026-01-02T03:04.5",
            "2026-01-02T03:04Z+02:00",
            "2026-W011T03:04",
            "2026-01-02T03:04:05.12a",
            "2025-W53-1",
            "2026-01-02T03:04:05+02:3",
            "",
            "2026-01-02T03:04:05:06",
            "2026-01-02T03:04+é",
        ] {
            assert_eq!(moment(text), None, "{text}");
        }
    }
}

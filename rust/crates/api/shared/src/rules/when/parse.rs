/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.829565
+ Revised: 	2026/12/25 15:41:04.346378
*/

//! Reading `2020-01-02T03:04:05.678+02:00` one character at a time, because a refusal names the
//! part that is wrong.

use chrono::{DateTime, NaiveDate, NaiveTime};

use super::Written;

type Read<T> = Result<T, &'static str>;

const SHORT: &str = "input is too short";
const EXTRA: &str = "unexpected extra characters at the end of the input";
const DATE_CHARS: usize = 10;
const DAY_S: i32 = 24 * 60 * 60;
/// More seconds than this since 1970 are thousandths of one.
const MOST_SECONDS: f64 = 2e10;

fn number(digits: &[u8], problem: &'static str) -> Read<u32> {
    let mut value = 0;
    for digit in digits {
        if !digit.is_ascii_digit() {
            return Err(problem);
        }
        value = value * 10 + u32::from(digit - b'0');
    }
    Ok(value)
}

/// The first ten characters.
fn day(text: &[u8]) -> Read<NaiveDate> {
    let Some(text) = text.first_chunk::<DATE_CHARS>() else {
        return Err(SHORT);
    };
    let year = number(&text[..4], "invalid character in year")?;
    if text[4] != b'-' {
        return Err("invalid date separator, expected `-`");
    }
    let month = number(&text[5..7], "invalid character in month")?;
    if text[7] != b'-' {
        return Err("invalid date separator, expected `-`");
    }
    let day = number(&text[8..], "invalid character in day")?;
    if !(1..=12).contains(&month) {
        return Err("month value is outside expected range of 1-12");
    }
    NaiveDate::from_ymd_opt(year.cast_signed(), month, day)
        .ok_or("day value is outside expected range")
}

/// A date and nothing else.
pub(super) fn date(text: &str) -> Read<NaiveDate> {
    let day = day(text.as_bytes())?;
    if text.len() == DATE_CHARS {
        Ok(day)
    } else {
        Err(EXTRA)
    }
}

/// `03:04`, and what follows.
fn hour_and_minute(text: &[u8]) -> Read<((u32, u32), &[u8])> {
    let Some((start, rest)) = text.split_first_chunk::<5>() else {
        return Err(SHORT);
    };
    let hour = number(&start[..2], "invalid character in hour")?;
    if start[2] != b':' {
        return Err("invalid time separator, expected `:`");
    }
    let minute = number(&start[3..], "invalid character in minute")?;
    if hour > 23 {
        return Err("hour value is outside expected range of 0-23");
    }
    if minute > 59 {
        return Err("minute value is outside expected range of 0-59");
    }
    Ok(((hour, minute), rest))
}

/// `:05.678`, all of which may be missing, and what follows: seconds and millionths of one.
fn second(text: &[u8]) -> Read<((u32, u32), &[u8])> {
    let Some(rest) = text.strip_prefix(b":") else {
        return Ok(((0, 0), text));
    };
    let Some((digits, rest)) = rest.split_first_chunk::<2>() else {
        return Err(SHORT);
    };
    let second = number(digits, "invalid character in second")?;
    if second > 59 {
        return Err("second value is outside expected range of 0-59");
    }
    let Some(fraction) = rest.strip_prefix(b".").or_else(|| rest.strip_prefix(b",")) else {
        return Ok(((second, 0), rest));
    };
    let length = fraction
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if length == 0 {
        return Err("second fraction digits missing after `.`");
    }
    // Digits past the millionths are dropped.
    let digit = |place: usize| {
        let digit = fraction[..length].get(place);
        digit.map_or(0, |digit| u32::from(digit - b'0'))
    };
    let micros = (0..6).fold(0, |micros, place| micros * 10 + digit(place));
    Ok(((second, micros), &fraction[length..]))
}

/// `Z`, `+02:00` or `+0200`, or nothing: seconds east of UTC.
fn offset(text: &[u8]) -> Read<Option<i32>> {
    let (sign, rest) = match text.split_first() {
        None => return Ok(None),
        Some((b'Z' | b'z', [])) => return Ok(Some(0)),
        Some((b'Z' | b'z', _)) => return Err(EXTRA),
        Some((b'+', rest)) => (1, rest),
        Some((b'-', rest)) => (-1, rest),
        Some(_) => return Err("invalid timezone sign"),
    };
    let (hour_problem, minute_problem) = ("invalid timezone hour", "invalid timezone minute");
    let (hours, rest) = rest.split_first_chunk::<2>().ok_or(hour_problem)?;
    let hours = number(hours, hour_problem)?;
    let rest = rest.strip_prefix(b":").unwrap_or(rest);
    let (minutes, rest) = rest.split_first_chunk::<2>().ok_or(minute_problem)?;
    let minutes = number(minutes, minute_problem)?;
    if minutes > 59 {
        return Err("timezone minute value is outside expected range of 0-59");
    }
    let seconds = (hours * 3600 + minutes * 60).cast_signed();
    if seconds >= DAY_S {
        return Err("timezone offset must be less than 24 hours");
    }
    if rest.is_empty() {
        Ok(Some(sign * seconds))
    } else {
        Err(EXTRA)
    }
}

/// A date and a time.
pub(super) fn moment(text: &str) -> Read<Written> {
    let bytes = text.as_bytes();
    let day = day(bytes)?;
    let rest = match bytes.get(DATE_CHARS..).and_then(<[u8]>::split_first) {
        None => return Err(SHORT),
        Some((b'T' | b't' | b'_' | b' ', rest)) => rest,
        Some(_) => return Err("invalid datetime separator, expected `T`, `t`, `_` or space"),
    };
    let ((hour, minute), rest) = hour_and_minute(rest)?;
    let ((second, micros), rest) = second(rest)?;
    let offset = offset(rest)?;
    let time = NaiveTime::from_hms_micro_opt(hour, minute, second, micros).unwrap_or_default();
    Ok(Written {
        local: day.and_time(time),
        offset,
    })
}

/// The moment so many seconds after 1970 began.
#[expect(
    clippy::cast_possible_truncation,
    reason = "past the limits it is no date either"
)]
pub(super) fn from_epoch(number: f64) -> Read<Written> {
    let seconds = if number.abs() > MOST_SECONDS {
        number / 1000.0
    } else {
        number
    };
    let micros = (seconds * 1e6).round() as i64;
    let read = DateTime::from_timestamp_micros(micros).filter(|moment| {
        use chrono::Datelike;
        (0..=9999).contains(&moment.year())
    });
    let past = if number > 0.0 {
        "dates after 9999 are not supported as unix timestamps"
    } else {
        "dates before 0000 are not supported as unix timestamps"
    };
    read.map(|moment| Written {
        local: moment.naive_utc(),
        offset: Some(0),
    })
    .ok_or(past)
}

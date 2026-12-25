/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.770513
+ Revised: 	2026/12/25 15:41:04.280367
*/

//! Dates and moments.

mod parse;

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use serde_json::Value;

use super::{Rule, wrong};
use crate::Problem;
use parse::{date, from_epoch, moment};

const YEAR_ZERO: &str = "year 0 is out of range";

/// A moment as it was written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Written {
    /// The date and the time on the clock.
    pub local: NaiveDateTime,
    /// How far that clock is from UTC, in seconds east, if it was said.
    pub offset: Option<i32>,
}

impl Written {
    /// The moment. A clock nobody named counts as UTC's.
    #[must_use]
    pub fn utc(&self) -> DateTime<Utc> {
        let east = TimeDelta::seconds(self.offset.unwrap_or_default().into());
        let utc = self.local.checked_sub_signed(east);
        utc.unwrap_or(self.local).and_utc()
    }

    fn has_year(&self) -> bool {
        use chrono::Datelike;
        self.local.year() != 0
    }
}

/// Seconds since 1970, or thousandths of one when there are too many: written as a number or as
/// the text of one.
fn epoch(given: &Value) -> Option<Result<Written, &'static str>> {
    let seconds = match given {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => {
            let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
            let is_number = digits.len() < 20
                && digits.starts_with(|first: char| first.is_ascii_digit())
                && digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'.');
            text.parse().ok().filter(|_| is_number)?
        }
        _ => return None,
    };
    Some(from_epoch(seconds))
}

/// A moment.
#[derive(Debug, Clone, Copy)]
pub struct WrittenMoment;

impl Rule for WrittenMoment {
    type Out = Written;

    fn read(&self, given: &Value) -> Result<Written, Vec<Problem>> {
        const TYPE: &str = "Input should be a valid datetime";
        let refuse = |kind, words: String, why: &str| {
            let problem = Problem::new(kind, format!("{words}, {why}"), given.clone());
            wrong(problem.with("error", why))
        };
        let read = match (epoch(given), given) {
            (Some(Ok(read)), _) => read,
            (Some(Err(why)), _) => return refuse("datetime_parsing", TYPE.to_owned(), why),
            (None, Value::String(text)) => {
                // What isn't a moment may still be a date, and is refused as one if not.
                let day = |_| {
                    date(text).map(|day| Written {
                        local: day.into(),
                        offset: None,
                    })
                };
                match moment(text).or_else(day) {
                    Ok(read) => read,
                    Err(why) => {
                        let words = format!("{TYPE} or date");
                        return refuse("datetime_from_date_parsing", words, why);
                    }
                }
            }
            _ => return wrong(Problem::new("datetime_type", TYPE, given.clone())),
        };
        if read.has_year() {
            Ok(read)
        } else {
            refuse("datetime_parsing", TYPE.to_owned(), YEAR_ZERO)
        }
    }
}

/// A date.
#[derive(Debug, Clone, Copy)]
pub struct Day;

impl Rule for Day {
    type Out = NaiveDate;

    fn read(&self, given: &Value) -> Result<NaiveDate, Vec<Problem>> {
        const TYPE: &str = "Input should be a valid date";
        let refuse = |kind, words: &str, why: &str| {
            let problem = Problem::new(kind, format!("{TYPE}{words}, {why}"), given.clone());
            wrong(problem.with("error", why))
        };
        let read = match (epoch(given), given) {
            (Some(read), _) => read,
            (None, Value::String(text)) => date(text).map_or_else(
                |_| moment(text),
                |day| {
                    Ok(Written {
                        local: day.into(),
                        offset: None,
                    })
                },
            ),
            _ => return wrong(Problem::new("date_type", TYPE, given.clone())),
        };
        let read = match read {
            Ok(read) => read,
            Err(why) => return refuse("date_from_datetime_parsing", " or datetime", why),
        };
        if !read.has_year() {
            return refuse("date_parsing", " in the format YYYY-MM-DD", YEAR_ZERO);
        }
        if read.local.time() != chrono::NaiveTime::MIN {
            let msg = "Datetimes provided to dates should have zero time - e.g. be exact dates";
            let problem = Problem::new("date_from_datetime_inexact", msg, given.clone());
            return wrong(problem);
        }
        Ok(read.local.date())
    }
}

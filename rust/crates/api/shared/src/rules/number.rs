/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.581800
+ Revised: 	2026/12/28 06:30:07.235032
*/

//! Numbers.

use serde_json::{Number as Json, Value};

use super::{Rule, wrong};
use crate::Problem;

/// How a number may not pass a limit: the problem's kind, its words and the limit's name.
#[derive(Debug, Clone, Copy)]
struct Side(&'static str, &'static str, &'static str);

const AT_LEAST: Side = Side("greater_than_equal", "greater than or equal to", "ge");
const AT_MOST: Side = Side("less_than_equal", "less than or equal to", "le");
const OVER: Side = Side("greater_than", "greater than", "gt");
const FINITE: &str = "Input should be a finite number";

fn past(Side(kind, words, name): Side, limit: (String, Value), given: &Value) -> Vec<Problem> {
    let (written, limit) = limit;
    let msg = format!("Input should be {words} {written}");
    vec![Problem::new(kind, msg, given).with(name, limit)]
}

/// A whole number. One too large for the database is as large as a number here can be.
#[derive(Debug, Clone, Copy)]
pub struct Whole {
    least: i64,
    most: i64,
}

impl Whole {
    /// Any whole number.
    #[must_use]
    pub const fn any() -> Self {
        Self::between(i64::MIN, i64::MAX)
    }

    /// One from `least` to `most`, both included.
    #[must_use]
    pub const fn between(least: i64, most: i64) -> Self {
        Self { least, most }
    }

    /// One of at least this.
    #[must_use]
    pub const fn from(least: i64) -> Self {
        Self::between(least, i64::MAX)
    }
}

/// A whole number written as pydantic takes it: spaces round it, a sign, `1_000` and `5.0` are fine.
fn written_whole(text: &str) -> Option<i64> {
    let text = text.trim();
    let whole = match text.split_once('.') {
        Some((whole, zeros)) if zeros.bytes().all(|digit| digit == b'0') => whole,
        Some(_) => return None,
        None => text,
    };
    let digits = whole.strip_prefix(['+', '-']).unwrap_or(whole);
    let is_number = digits
        .split('_')
        .all(|group| !group.is_empty() && group.bytes().all(|digit| digit.is_ascii_digit()));
    let limit = if whole.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    };
    is_number.then(|| whole.replace('_', "").parse().unwrap_or(limit))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "past the limits it becomes the limit"
)]
fn whole_of(number: &Json) -> Option<i64> {
    if let Some(whole) = number.as_i64() {
        return Some(whole);
    }
    let number = number.as_f64()?;
    (number.fract() == 0.0).then_some(number as i64)
}

impl Rule for Whole {
    type Out = i64;

    fn read(&self, given: &Value) -> Result<i64, Vec<Problem>> {
        const TYPE: &str = "Input should be a valid integer";
        let refuse = |kind, why: &str| {
            let problem = Problem::new(kind, format!("{TYPE}{why}"), given);
            vec![problem]
        };
        let number = match given {
            Value::Bool(flag) => i64::from(*flag),
            Value::Number(number) => whole_of(number)
                .ok_or_else(|| refuse("int_from_float", ", got a number with a fractional part"))?,
            Value::String(text) => written_whole(text)
                .ok_or_else(|| refuse("int_parsing", ", unable to parse string as an integer"))?,
            _ => return Err(refuse("int_type", "")),
        };
        if number > self.most {
            Err(past(
                AT_MOST,
                (self.most.to_string(), self.most.into()),
                given,
            ))
        } else if number < self.least {
            Err(past(
                AT_LEAST,
                (self.least.to_string(), self.least.into()),
                given,
            ))
        } else {
            Ok(number)
        }
    }
}

/// A number with or without a fraction.
#[derive(Debug, Clone, Copy)]
pub struct Number {
    least: Option<f64>,
    over: Option<f64>,
    most: Option<f64>,
    step: Option<f64>,
}

impl Number {
    /// Any number.
    #[must_use]
    pub const fn any() -> Self {
        Self {
            least: None,
            over: None,
            most: None,
            step: None,
        }
    }

    /// One from `least` to `most`, both included.
    #[must_use]
    pub const fn between(least: f64, most: f64) -> Self {
        Self {
            least: Some(least),
            most: Some(most),
            ..Self::any()
        }
    }

    /// One over `limit` and up to `most`.
    #[must_use]
    pub const fn over(limit: f64, most: f64) -> Self {
        Self {
            over: Some(limit),
            most: Some(most),
            ..Self::any()
        }
    }

    /// One that is a number of whole steps.
    #[must_use]
    pub const fn in_steps(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    /// What is no number at all (`nan`) is past every limit, as pydantic has it, and endless ones past one
    /// of them. Without a limit to name they are refused all the same: nothing can be done with either.
    fn check(&self, number: f64, given: &Value) -> Result<(), Vec<Problem>> {
        let limit = |limit: f64| (limit.to_string(), Value::from(limit));
        let is_broken = |step: &f64| number.is_finite() && number % step != 0.0;
        if let Some(step) = self.step.filter(is_broken) {
            let msg = format!("Input should be a multiple of {step}");
            let problem = Problem::new("multiple_of", msg, given);
            return wrong(problem.with("multiple_of", step));
        }
        let is_none = number.is_nan();
        if let Some(most) = self.most.filter(|most| is_none || number > *most) {
            return Err(past(AT_MOST, limit(most), given));
        }
        if let Some(least) = self.least.filter(|least| is_none || number < *least) {
            return Err(past(AT_LEAST, limit(least), given));
        }
        if let Some(over) = self.over.filter(|over| is_none || number <= *over) {
            return Err(past(OVER, limit(over), given));
        }
        if number.is_finite() {
            Ok(())
        } else {
            wrong(Problem::new("finite_number", FINITE, given))
        }
    }
}

impl Rule for Number {
    type Out = f64;

    fn read(&self, given: &Value) -> Result<f64, Vec<Problem>> {
        const TYPE: &str = "Input should be a valid number";
        let number = match given {
            Value::Bool(flag) => f64::from(u8::from(*flag)),
            Value::Number(number) => number.as_f64().unwrap_or(f64::MAX),
            Value::String(text) => text.trim().replace('_', "").parse().map_err(|_| {
                let msg = format!("{TYPE}, unable to parse string as a number");
                vec![Problem::new("float_parsing", msg, given)]
            })?,
            _ => return wrong(Problem::new("float_type", TYPE, given)),
        };
        self.check(number, given)?;
        Ok(number)
    }
}

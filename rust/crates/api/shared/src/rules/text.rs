/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.704701
+ Revised: 	2026/12/25 15:41:04.216163
*/

//! Texts.

use renar_model_auth::read_address;
use serde_json::Value;

use super::{Rule, check_count, wrong};
use crate::Problem;

type Check = fn(&str) -> Result<(), String>;
type Pattern = (&'static str, fn(&str) -> bool);

/// A text.
#[derive(Debug, Clone)]
pub struct Text {
    is_trimmed: bool,
    is_nullable: bool,
    lengths: (usize, usize),
    pattern: Option<Pattern>,
    own: Vec<Check>,
    last: Vec<Check>,
}

fn has_no_nul(text: &str) -> Result<(), String> {
    if text.contains('\0') {
        Err("must not contain NUL bytes".to_owned())
    } else {
        Ok(())
    }
}

impl Text {
    /// Any text.
    #[must_use]
    pub const fn any() -> Self {
        Self {
            is_trimmed: false,
            is_nullable: false,
            lengths: (0, usize::MAX),
            pattern: None,
            own: Vec::new(),
            last: Vec::new(),
        }
    }

    /// One the database can hold: without the character 0.
    #[must_use]
    pub fn storable() -> Self {
        Self::any().checked(has_no_nul)
    }

    /// The same without the spaces round it.
    #[must_use]
    pub fn trimmed() -> Self {
        Self {
            is_trimmed: true,
            ..Self::storable()
        }
    }

    /// The type of a field that may also be null. pydantic then counts the characters after the
    /// type's own checks instead of before them, and in other words.
    #[must_use]
    pub const fn nullable(mut self) -> Self {
        self.is_nullable = true;
        self
    }

    /// With this many characters.
    #[must_use]
    pub const fn long(mut self, least: usize, most: usize) -> Self {
        self.lengths = (least, most);
        self
    }

    /// With at most this many characters.
    #[must_use]
    pub const fn at_most(self, most: usize) -> Self {
        self.long(0, most)
    }

    /// That fits a pattern; `written` is what a problem calls it.
    #[must_use]
    pub const fn like(mut self, written: &'static str, fits: fn(&str) -> bool) -> Self {
        self.pattern = Some((written, fits));
        self
    }

    /// That also passes a check of its type.
    #[must_use]
    pub fn checked(mut self, check: Check) -> Self {
        self.own.push(check);
        self
    }

    /// That also passes a check, made once all else is right.
    #[must_use]
    pub fn then(mut self, check: Check) -> Self {
        self.last.push(check);
        self
    }

    fn check_length(&self, text: &str, given: &Value) -> Result<(), Vec<Problem>> {
        let count = text.chars().count();
        if self.is_nullable && !self.own.is_empty() {
            return check_count(("Value", count), self.lengths, given);
        }
        let (least, most) = self.lengths;
        let (kind, side, name, limit) = if count > most {
            ("string_too_long", "most", "max_length", most)
        } else if count < least {
            ("string_too_short", "least", "min_length", least)
        } else {
            return Ok(());
        };
        let plural = if limit == 1 { "" } else { "s" };
        let msg = format!("String should have at {side} {limit} character{plural}");
        wrong(Problem::new(kind, msg, given.clone()).with(name, limit))
    }

    fn check_pattern(&self, text: &str, given: &Value) -> Result<(), Vec<Problem>> {
        match self.pattern {
            Some((written, fits)) if !fits(text) => {
                let msg = format!("String should match pattern '{written}'");
                let problem = Problem::new("string_pattern_mismatch", msg, given.clone());
                wrong(problem.with("pattern", written))
            }
            _ => Ok(()),
        }
    }
}

fn text_of(given: &Value) -> Result<&str, Vec<Problem>> {
    let msg = "Input should be a valid string";
    let problem = || vec![Problem::new("string_type", msg, given.clone())];
    given.as_str().ok_or_else(problem)
}

fn run(checks: &[Check], text: &str, given: &Value) -> Result<(), Vec<Problem>> {
    let refused = |reason: String| vec![Problem::refused(&reason, given.clone())];
    checks
        .iter()
        .try_for_each(|check| check(text))
        .map_err(refused)
}

impl Rule for Text {
    type Out = String;

    fn read(&self, given: &Value) -> Result<String, Vec<Problem>> {
        let whole = text_of(given)?;
        let text = if self.is_trimmed { whole.trim() } else { whole };
        if self.is_nullable {
            run(&self.own, text, given)?;
        }
        self.check_length(text, given)?;
        self.check_pattern(text, given)?;
        if !self.is_nullable {
            run(&self.own, text, given)?;
        }
        run(&self.last, text, given)?;
        Ok(text.to_owned())
    }
}

/// An e-mail address.
#[derive(Debug, Clone, Copy)]
pub struct Email;

impl Rule for Email {
    type Out = String;

    fn read(&self, given: &Value) -> Result<String, Vec<Problem>> {
        read_address(text_of(given)?).map_err(|reason| {
            let msg = format!("value is not a valid email address: {reason}");
            let problem = Problem::new("value_error", msg, given.clone());
            vec![problem.with("reason", reason.to_string())]
        })
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.860332
+ Revised: 	2026/12/27 18:12:54.270225
*/

//! Reading the environment: every value that can't be used is noted by its name, and all are told at once.

use std::collections::HashMap;
use std::fmt;

use crate::Secret;

/// A setting that can't be used, and why; never its value, which may be a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The setting's name.
    pub name: String,
    /// What is wrong with it.
    pub reason: &'static str,
}

/// The settings that stopped the server.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct Refused(pub Vec<Problem>);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines: Vec<_> = self
            .0
            .iter()
            .map(|problem| format!("{} {}", problem.name, problem.reason))
            .collect();
        f.write_str(&lines.join("; "))
    }
}

/// The environment being read.
#[derive(Default)]
pub struct Env {
    values: HashMap<String, String>,
    problems: Vec<Problem>,
}

impl Env {
    /// The environment of this process.
    #[must_use]
    pub fn of_process() -> Self {
        let readable = |(name, value): (std::ffi::OsString, std::ffi::OsString)| {
            Some((name.into_string().ok()?, value.into_string().ok()?))
        };
        Self::of(std::env::vars_os().filter_map(readable))
    }

    /// An environment given as pairs. Names count in any case, as they always have.
    pub fn of(values: impl IntoIterator<Item = (String, String)>) -> Self {
        let values = values
            .into_iter()
            .map(|(name, value)| (name.to_uppercase(), value))
            .collect();
        Self {
            values,
            problems: Vec::new(),
        }
    }

    /// Notes a setting that can't be used.
    pub(crate) fn refuse(&mut self, name: &str, reason: &'static str) {
        self.problems.push(Problem {
            name: name.to_owned(),
            reason,
        });
    }

    pub(crate) fn text(&self, name: &str, default: &str) -> String {
        self.values
            .get(name)
            .map_or(default, String::as_str)
            .to_owned()
    }

    pub(crate) fn secret(&self, name: &str, default: &str) -> Secret {
        Secret::new(self.text(name, default))
    }

    pub(crate) fn required_secret(&mut self, name: &str) -> Secret {
        if !self.values.contains_key(name) {
            self.refuse(name, "must be set");
        }
        self.secret(name, "")
    }

    /// The setting read by `parse`, or its default when it isn't set or can't be read.
    pub(crate) fn parsed<T>(
        &mut self,
        name: &str,
        default: T,
        (parse, wanted): (fn(&str) -> Option<T>, &'static str),
    ) -> T {
        let Some(value) = self.values.get(name) else {
            return default;
        };
        parse(value).unwrap_or_else(|| {
            self.refuse(name, wanted);
            default
        })
    }

    pub(crate) fn number(&mut self, name: &str, default: i64) -> i64 {
        self.parsed(name, default, (whole_number, "must be a whole number"))
    }

    pub(crate) fn positive(&mut self, name: &str, default: i64) -> i64 {
        let read = |text: &str| whole_number(text).filter(|number| *number >= 1);
        self.parsed(
            name,
            default,
            (read, "must be a whole number of at least 1"),
        )
    }

    /// How many there may be of something.
    pub(crate) fn count(&mut self, name: &str, default: u32) -> u32 {
        let read = |text: &str| {
            let count = u32::try_from(whole_number(text)?).ok()?;
            (count >= 1).then_some(count)
        };
        let wanted = "must be a whole number from 1 to 4294967295";
        self.parsed(name, default, (read, wanted))
    }

    /// A switch that is on unless it is set to no.
    pub(crate) fn on_by_default(&mut self, name: &str) -> bool {
        self.parsed(name, true, (yes_or_no, "must be true or false"))
    }

    /// A switch that is off unless it is set to yes.
    pub(crate) fn off_by_default(&mut self, name: &str) -> bool {
        self.parsed(name, false, (yes_or_no, "must be true or false"))
    }

    pub(crate) fn list(&mut self, name: &str, default: &[&str]) -> Vec<String> {
        let default = default.iter().copied().map(str::to_owned).collect();
        // A JSON null means "not set".
        if self
            .values
            .get(name)
            .is_some_and(|text| text.trim() == "null")
        {
            return default;
        }
        let wanted = "must be a JSON list of texts, such as [\"a\", \"b\"]";
        self.parsed(name, default, (list, wanted))
    }

    /// `settings`, unless something was refused on the way.
    pub(crate) fn finish<T>(self, settings: T) -> Result<T, Refused> {
        if self.problems.is_empty() {
            Ok(settings)
        } else {
            Err(Refused(self.problems))
        }
    }
}

/// A whole number the way pydantic reads one from text: spaces around it, a sign, `1_000` and `5.0` are fine.
fn whole_number(text: &str) -> Option<i64> {
    let text = text.trim();
    let whole = match text.split_once('.') {
        Some((whole, zeros)) if !zeros.is_empty() && zeros.bytes().all(|digit| digit == b'0') => {
            whole
        }
        Some(_) => return None,
        None => text,
    };
    let digits = whole.strip_prefix(['+', '-']).unwrap_or(whole);
    let grouped = digits
        .split('_')
        .all(|group| !group.is_empty() && group.bytes().all(|digit| digit.is_ascii_digit()));
    if grouped {
        whole.replace('_', "").parse().ok()
    } else {
        None
    }
}

fn yes_or_no(text: &str) -> Option<bool> {
    match text.to_lowercase().as_str() {
        "1" | "true" | "t" | "yes" | "y" | "on" => Some(true),
        "0" | "false" | "f" | "no" | "n" | "off" => Some(false),
        _ => None,
    }
}

/// A JSON list of texts.
fn list(text: &str) -> Option<Vec<String>> {
    serde_json::from_str(text).ok()
}

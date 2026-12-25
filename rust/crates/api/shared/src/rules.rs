/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.320073
+ Revised: 	2026/12/25 15:41:03.847996
*/

//! What a field may be. Each rule reads a JSON value the way pydantic does, `"5"` for a number
//! included, and says what is wrong in its words.

mod choice;
mod flag;
mod list;
mod number;
#[cfg(test)]
mod tests;
mod text;
mod when;

use serde_json::Value;

use crate::Problem;

pub use choice::Choice;
pub use flag::Flag;
pub use list::List;
pub use number::{Number, Whole};
pub use text::{Email, Text};
pub use when::{Day, Written, WrittenMoment};

/// What a field may be.
pub trait Rule {
    /// What it is read as. Its empty value stands in for one that can't be used.
    type Out: Default;

    /// Reads it.
    ///
    /// # Errors
    ///
    /// What is wrong with it.
    fn read(&self, given: &Value) -> Result<Self::Out, Vec<Problem>>;
}

fn wrong<T>(problem: Problem) -> Result<T, Vec<Problem>> {
    Err(vec![problem])
}

/// How many things there are, as a problem says it.
fn items(count: usize) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} item{plural}")
}

/// Refuses something with too few or too many parts. `what` is `Value` or `List`.
fn check_count(
    (what, count): (&'static str, usize),
    (least, most): (usize, usize),
    given: &Value,
) -> Result<(), Vec<Problem>> {
    let (kind, side, name, limit) = if count < least {
        ("too_short", "least", "min_length", least)
    } else if count > most {
        ("too_long", "most", "max_length", most)
    } else {
        return Ok(());
    };
    let limit_items = items(limit);
    let msg = format!("{what} should have at {side} {limit_items} after validation, not {count}");
    let problem = Problem::new(kind, msg, given.clone()).with("field_type", what);
    wrong(problem.with(name, limit).with("actual_length", count))
}

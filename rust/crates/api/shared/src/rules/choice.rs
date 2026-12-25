/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.396416
+ Revised: 	2026/12/25 15:41:03.909189
*/

//! One of a few names.

use serde_json::Value;

use super::{Rule, wrong};
use crate::Problem;

/// One of a few names, each with what it means.
#[derive(Debug, Clone, Copy)]
pub struct Choice<T: 'static> {
    kind: &'static str,
    names: &'static [(&'static str, T)],
}

impl<T> Choice<T> {
    /// One of the names of a Python `Enum`.
    #[must_use]
    pub const fn of(names: &'static [(&'static str, T)]) -> Self {
        Self {
            kind: "enum",
            names,
        }
    }

    /// One of the names of a Python `Literal`, whose problem has another kind.
    #[must_use]
    pub const fn literal(names: &'static [(&'static str, T)]) -> Self {
        Self {
            kind: "literal_error",
            names,
        }
    }

    /// `'a', 'b' or 'c'`
    fn expected(&self) -> String {
        let quoted: Vec<String> = self
            .names
            .iter()
            .map(|(name, _)| format!("'{name}'"))
            .collect();
        match quoted.split_last() {
            Some((last, others)) if !others.is_empty() => {
                format!("{} or {last}", others.join(", "))
            }
            _ => quoted.concat(),
        }
    }
}

impl<T: Copy + Default> Rule for Choice<T> {
    type Out = T;

    fn read(&self, given: &Value) -> Result<T, Vec<Problem>> {
        let named = |name: &str| self.names.iter().find(|(known, _)| *known == name);
        if let Some((_, value)) = given.as_str().and_then(named) {
            return Ok(*value);
        }
        let expected = self.expected();
        let msg = format!("Input should be {expected}");
        wrong(Problem::new(self.kind, msg, given.clone()).with("expected", expected))
    }
}

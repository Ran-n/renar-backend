/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.390644
+ Revised: 	2026/12/25 14:35:50.390644
*/

//! The fields of a JSON body, checked one by one, with every problem told at once.

use serde_json::{Map, Value};

use crate::{ApiError, Problem};

/// The members of a body being read.
pub struct Fields {
    members: Map<String, Value>,
    problems: Vec<Problem>,
}

impl Fields {
    /// The members of a body.
    ///
    /// # Errors
    ///
    /// When it isn't an object.
    pub fn of(body: Value) -> Result<Self, ApiError> {
        match body {
            Value::Object(members) => Ok(Self {
                members,
                problems: Vec::new(),
            }),
            other => {
                let msg = "Input should be a valid dictionary or object to extract fields from";
                Err(Problem::new("model_attributes_type", msg, other).into())
            }
        }
    }

    /// A text of at most `longest` characters that must be there. An empty one stands in for one
    /// with a problem, until [`Fields::finish`].
    pub fn text(&mut self, name: &'static str, longest: usize) -> String {
        let problem = match self.members.get(name) {
            None => {
                let whole = Value::Object(self.members.clone());
                Problem::new("missing", "Field required", whole)
            }
            Some(Value::String(text)) if text.chars().count() <= longest => return text.clone(),
            Some(long @ Value::String(_)) => {
                let msg = format!("String should have at most {longest} characters");
                Problem::new("string_too_long", msg, long.clone()).with("max_length", longest)
            }
            Some(other) => Problem::new(
                "string_type",
                "Input should be a valid string",
                other.clone(),
            ),
        };
        self.problems.push(problem.at(name));
        String::new()
    }

    /// # Errors
    ///
    /// Every problem found on the way.
    pub fn finish(self) -> Result<(), ApiError> {
        if self.problems.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Invalid(self.problems))
        }
    }
}

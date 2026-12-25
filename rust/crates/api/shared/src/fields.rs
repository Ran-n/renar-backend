/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:17.789531
+ Revised: 	2026/12/25 20:57:15.787644
*/

//! The fields of a request, read one by one by [`Rule`]s, with every problem told at once. The
//! words are pydantic's, because the Python server's answers have them.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::failure::Input;
use crate::{ApiError, Problem, Rule};

/// What a missing field's problem quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quoted {
    /// Everything given beside it.
    Whole,
    /// Nothing.
    Nothing,
}

/// A field that says more by being null than by being left out.
#[derive(Debug, Clone, PartialEq)]
pub enum Given<T> {
    /// It isn't there.
    Absent,
    /// It is null.
    Null,
    /// It has a value.
    Value(T),
}

impl<T> Given<T> {
    /// The value, if there is one.
    pub fn value(self) -> Option<T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Absent | Self::Null => None,
        }
    }
}

/// The fields of one part of a request.
pub struct Fields {
    members: Arc<Map<String, Value>>,
    /// `body`, `query`, `path`; none for something nested.
    part: Option<&'static str>,
    quoted: Quoted,
    /// The whole was refused, so its fields say nothing.
    is_refused: bool,
    problems: Vec<Problem>,
    /// The names asked for that were there.
    present: Vec<&'static str>,
}

fn not_an_object(input: Value) -> Problem {
    let msg = "Input should be a valid dictionary or object to extract fields from";
    Problem::new("model_attributes_type", msg, input)
}

fn missing(input: impl Into<Input>) -> Problem {
    Problem::new("missing", "Field required", input)
}

impl Fields {
    fn new(part: Option<&'static str>, members: Map<String, Value>, quoted: Quoted) -> Self {
        Self {
            members: Arc::new(members),
            part,
            quoted,
            is_refused: false,
            problems: Vec::new(),
            present: Vec::new(),
        }
    }

    /// Those of a request that brings none.
    #[must_use]
    pub fn none() -> Self {
        Self::of_texts("body", [])
    }

    /// Fields that came as texts, in the query, the path or a form.
    pub(crate) fn of_texts(
        part: &'static str,
        texts: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        let members = texts
            .into_iter()
            .map(|(name, text)| (name, Value::String(text)))
            .collect();
        Self::new(Some(part), members, Quoted::Nothing)
    }

    /// The same, where each of `names` holds the list of all its values, if it is there.
    pub(crate) fn of_lists(
        part: &'static str,
        (texts, names): (impl IntoIterator<Item = (String, String)>, &[&str]),
    ) -> Self {
        let mut members = Map::new();
        for (name, text) in texts {
            let text = Value::String(text);
            if !names.contains(&name.as_str()) {
                members.insert(name, text);
            } else if let Some(Value::Array(list)) = members.get_mut(&name) {
                list.push(text);
            } else {
                members.insert(name, Value::Array(vec![text]));
            }
        }
        Self::new(Some(part), members, Quoted::Nothing)
    }

    /// The fields of a JSON body, `None` when there was no body. A body that isn't an object is a
    /// problem already.
    pub(crate) fn of_body(body: Option<Value>) -> Self {
        let (members, problem) = match body {
            Some(Value::Object(members)) => (members, None),
            Some(other) => (Map::new(), Some(not_an_object(other))),
            None => (Map::new(), Some(missing(Value::Null))),
        };
        let mut fields = Self::new(Some("body"), members, Quoted::Whole);
        fields.is_refused = problem.is_some();
        fields.problems.extend(problem);
        fields
    }

    /// The same fields, read as one Python model: a missing one's problem quotes them all.
    #[must_use]
    pub fn quoting_all(mut self) -> Self {
        self.quoted = Quoted::Whole;
        self
    }

    /// The fields of an object that didn't come as a request's body, such as one in a file, to be
    /// held to the rules a body is.
    #[must_use]
    pub fn of_object(members: Map<String, Value>) -> Self {
        Self::new(None, members, Quoted::Whole)
    }

    /// The names asked for so far that were there.
    #[must_use]
    pub fn present(&self) -> &[&'static str] {
        &self.present
    }

    fn note(&mut self, name: &'static str, problems: Vec<Problem>) {
        let placed = problems.into_iter().map(|problem| problem.under(name));
        self.problems.extend(placed);
    }

    fn read<R: Rule>(&mut self, name: &'static str, rule: &R) -> Option<R::Out> {
        let read = rule.read(self.members.get(name)?);
        self.present.push(name);
        Some(read.unwrap_or_else(|problems| {
            self.note(name, problems);
            R::Out::default()
        }))
    }

    /// A field that must be there. When it isn't, or can't be used, an empty value stands in for
    /// it until [`Fields::finish`].
    pub fn required<R: Rule>(&mut self, name: &'static str, rule: &R) -> R::Out {
        if let Some(value) = self.read(name, rule) {
            return value;
        }
        if !self.is_refused {
            let problem = match self.quoted {
                Quoted::Whole => missing(Arc::clone(&self.members)),
                Quoted::Nothing => missing(Value::Null),
            };
            self.note(name, vec![problem]);
        }
        R::Out::default()
    }

    /// A field that may be left out, but not null.
    pub fn or<R: Rule>(&mut self, name: &'static str, rule: &R, otherwise: R::Out) -> R::Out {
        self.read(name, rule).unwrap_or(otherwise)
    }

    /// A field that may be left out or null, which mean different things.
    pub fn given<R: Rule>(&mut self, name: &'static str, rule: &R) -> Given<R::Out> {
        match self.members.get(name) {
            None => Given::Absent,
            Some(Value::Null) => {
                self.present.push(name);
                Given::Null
            }
            Some(_) => self.read(name, rule).map_or(Given::Absent, Given::Value),
        }
    }

    /// A field that may be left out or null, which mean the same.
    pub fn optional<R: Rule>(&mut self, name: &'static str, rule: &R) -> Option<R::Out> {
        self.given(name, rule).value()
    }

    /// Notes a problem of the fields together.
    pub fn refuse(&mut self, reason: &str) {
        let whole = Arc::clone(&self.members);
        self.problems.push(Problem::refused(reason, whole));
    }

    /// Refuses every member that no rule read, for a body that takes no others. Call it once
    /// all of its own are read: a field that was null counts as read.
    pub fn refuse_others(&mut self) {
        let others: Vec<(String, Value)> = self
            .members
            .iter()
            .filter(|(name, _)| !self.present.contains(&name.as_str()))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        for (name, value) in others {
            let msg = "Extra inputs are not permitted";
            let problem = Problem::new("extra_forbidden", msg, value);
            self.problems.push(problem.under(name));
        }
    }

    /// Whether every field read so far can be used. A rule about several together is only asked
    /// then.
    #[must_use]
    pub const fn is_sound(&self) -> bool {
        self.problems.is_empty()
    }

    fn placed(self) -> Vec<Problem> {
        let part = self.part;
        let place = |problem: Problem| match part {
            Some(part) => problem.under(part),
            None => problem,
        };
        self.problems.into_iter().map(place).collect()
    }

    /// # Errors
    ///
    /// Every problem found on the way.
    pub fn finish(self) -> Result<(), ApiError> {
        Self::finish_all([self])
    }

    /// Ends the reading of several parts of a request: path, query and body, in this order.
    ///
    /// # Errors
    ///
    /// Every problem found on the way.
    pub fn finish_all<const PARTS: usize>(parts: [Self; PARTS]) -> Result<(), ApiError> {
        let problems: Vec<Problem> = parts.into_iter().flat_map(Self::placed).collect();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Invalid(problems))
        }
    }
}

/// An object inside another, read by a function.
pub struct Nested<T>(pub fn(&mut Fields) -> T);

impl<T: Default> Rule for Nested<T> {
    type Out = T;

    fn read(&self, given: &Value) -> Result<T, Vec<Problem>> {
        let Value::Object(members) = given else {
            return Err(vec![not_an_object(given.clone())]);
        };
        let mut fields = Fields::new(None, members.clone(), Quoted::Whole);
        let value = (self.0)(&mut fields);
        if fields.is_sound() {
            Ok(value)
        } else {
            Err(fields.placed())
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Fields;
    use crate::{ApiError, Flag};

    #[test]
    fn a_member_no_rule_read_is_refused() {
        let body = json!({"known": true, "empty": null, "other": 1});
        let mut fields = Fields::of_body(Some(body));
        fields.optional("known", &Flag);
        fields.optional("empty", &Flag);
        fields.refuse_others();
        let Err(ApiError::Invalid(problems)) = fields.finish() else {
            panic!("the other member was taken");
        };
        let told = serde_json::to_value(problems).expect("problems serialise");
        assert_eq!(
            told,
            json!([{"type": "extra_forbidden", "loc": ["body", "other"],
                    "msg": "Extra inputs are not permitted", "input": 1}])
        );
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.329620
+ Revised: 	2026/12/28 04:43:51.849586
*/

//! Why a request isn't answered as asked.

use std::io::{self, Write};

use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::response::Response;
use renar_platform_database::{Failure, Kind};
use serde::Serialize;
use serde_json::{Map, Value, json as value};

use crate::Asked;
use crate::answer::{detail, json, retry_after, set};

/// The answer while the database can't keep up: trying again may work.
pub const BUSY: &str = "The server is busy, please try again";
const STALE: &str = "Temporary server error, please retry";
const UNSTORABLE: &str =
    "A value in the request is out of range or otherwise unstorable for its field";

/// The most of a value that a problem quotes, in bytes. A body may be 20 MB long, and each of its
/// problems quotes something.
const LONGEST_QUOTE: usize = 1024;

/// What a problem quotes of the request: the value itself while it is short, and otherwise a text of
/// how it begins. Made here alone, so that no rule can quote more.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Input(Value);

/// The start of what is written into it. It fails when there is more.
struct Start(Vec<u8>);

impl Write for Start {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let taken = bytes.len().min(LONGEST_QUOTE - self.0.len());
        self.0.extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How the JSON of a value begins, when it is too long to be quoted whole. No more of it is written
/// than that.
fn start_of(value: &impl Serialize) -> Option<Value> {
    let mut start = Start(Vec::new());
    serde_json::to_writer(&mut start, value).err()?;
    let whole = start.0.utf8_chunks().next();
    let whole = whole.map_or("", |chunk| chunk.valid());
    Some(Value::String(format!("{whole}…")))
}

impl From<&Value> for Input {
    fn from(value: &Value) -> Self {
        if let Value::String(text) = value {
            if text.len() <= LONGEST_QUOTE {
                return Self(value.clone());
            }
            let end = text.floor_char_boundary(LONGEST_QUOTE);
            return Self(Value::String(format!("{}…", &text[..end])));
        }
        Self(start_of(value).unwrap_or_else(|| value.clone()))
    }
}

impl From<Value> for Input {
    fn from(value: Value) -> Self {
        Self::from(&value)
    }
}

impl From<&Map<String, Value>> for Input {
    fn from(members: &Map<String, Value>) -> Self {
        Self(start_of(members).unwrap_or_else(|| Value::Object(members.clone())))
    }
}

/// A field that can't be used, in the form pydantic tells it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    #[serde(rename = "type")]
    kind: &'static str,
    loc: Vec<Value>,
    msg: String,
    input: Input,
    #[serde(skip_serializing_if = "Option::is_none")]
    ctx: Option<Map<String, Value>>,
}

impl Problem {
    /// A problem of `kind` with what was given as `input`. Where it is comes from whoever read it.
    #[must_use]
    pub fn new(kind: &'static str, msg: impl Into<String>, input: impl Into<Input>) -> Self {
        Self {
            kind,
            loc: Vec::new(),
            msg: msg.into(),
            input: input.into(),
            ctx: None,
        }
    }

    /// A value a rule of the server's own refuses.
    #[must_use]
    pub fn refused(reason: &str, input: impl Into<Input>) -> Self {
        Self::new("value_error", format!("Value error, {reason}"), input).with("error", value!({}))
    }

    /// The reason as the rule gave it, for a problem told outside a validation error.
    #[must_use]
    pub fn reason(&self) -> &str {
        self.msg.strip_prefix("Value error, ").unwrap_or(&self.msg)
    }

    /// The whole message, as a validation error has it. It never holds what was given.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.msg
    }

    /// The same inside a part of the request: `body`, a field's name, a position.
    #[must_use]
    pub fn under(mut self, place: impl Into<Value>) -> Self {
        self.loc.insert(0, place.into());
        self
    }

    /// The same with the rule that was broken.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.ctx
            .get_or_insert_default()
            .insert(name.to_owned(), value.into());
        self
    }
}

/// Why a request isn't answered as asked.
#[derive(Debug)]
pub enum ApiError {
    /// The caller is told why.
    Refused(StatusCode, &'static str),
    /// The caller is told why, in words made for this one.
    Explained(StatusCode, String),
    /// Nobody is signed in, or not any more.
    SignedOut(&'static str),
    /// Too many tries: the reason, and the seconds to wait.
    Throttled(&'static str, i64),
    /// There is no room for this one at the moment: the seconds to wait.
    Busy(i64),
    /// The request can't be used.
    Invalid(Vec<Problem>),
    /// The database failed.
    Database(Failure),
    /// A bug, or something of the server's own that is missing. The text is for the log only.
    Crash(String),
}

/// The body of a refusal that lists problems.
#[derive(Serialize)]
struct Told {
    detail: Vec<Problem>,
}

/// Nothing more can be said: the outermost layer answers a bare 500.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Crashed;

impl From<Failure> for ApiError {
    fn from(failure: Failure) -> Self {
        Self::Database(failure)
    }
}

impl ApiError {
    /// The answer, with what the log should know of it. `route` is the route's template.
    pub(crate) fn answer(self, asked: &Asked, route: &str) -> Result<Response, Crashed> {
        match self {
            Self::Refused(status, reason) => Ok(detail(status, reason)),
            Self::Explained(status, reason) => Ok(detail(status, &reason)),
            Self::SignedOut(reason) => {
                let mut response = detail(StatusCode::UNAUTHORIZED, reason);
                set(&mut response, WWW_AUTHENTICATE, "Bearer");
                Ok(response)
            }
            Self::Throttled(reason, seconds) => Ok(retry_after(
                detail(StatusCode::TOO_MANY_REQUESTS, reason),
                seconds,
            )),
            Self::Busy(seconds) => Ok(retry_after(
                detail(StatusCode::SERVICE_UNAVAILABLE, BUSY),
                seconds,
            )),
            Self::Invalid(detail) => {
                let status = StatusCode::UNPROCESSABLE_ENTITY;
                json(status, &Told { detail }).or(Err(Crashed))
            }
            Self::Database(failure) => database_answer(&failure, asked, route),
            Self::Crash(reason) => {
                tracing::error!("{} {route} failed: {reason}", asked.method);
                Err(Crashed)
            }
        }
    }
}

fn database_answer(failure: &Failure, asked: &Asked, route: &str) -> Result<Response, Crashed> {
    let method = &asked.method;
    let busy = || Ok(detail(StatusCode::SERVICE_UNAVAILABLE, BUSY));
    match failure.kind() {
        Kind::TimeLimit => {
            tracing::error!("{method} {route} hit the statement time limit: {failure}");
            busy()
        }
        Kind::Disconnected => {
            tracing::error!("{method} {route} lost its database connection: {failure}");
            busy()
        }
        Kind::LostLock => {
            tracing::warn!("{method} {route} lost a lock wait to another request: {failure}");
            busy()
        }
        Kind::StalePlan => {
            tracing::warn!("{method} {route} met a prepared plan from before a migration");
            Ok(detail(StatusCode::SERVICE_UNAVAILABLE, STALE))
        }
        Kind::Unstorable => {
            tracing::warn!("{method} {route}: a value can't be stored: {failure}");
            Ok(detail(StatusCode::UNPROCESSABLE_ENTITY, UNSTORABLE))
        }
        Kind::Other => {
            tracing::error!("{method} {route} failed in the database: {failure}");
            Err(Crashed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(value: &Value) -> Value {
        Input::from(value).0
    }

    #[test]
    fn a_short_value_is_quoted_as_it_is_and_a_long_one_by_its_start() {
        for short in [
            value!(null),
            value!({"a": [1, "é"]}),
            value!("x".repeat(LONGEST_QUOTE)),
        ] {
            assert_eq!(quoted(&short), short);
        }
        for long in [
            value!("é".repeat(LONGEST_QUOTE)),
            value!({ "a": "é".repeat(10 * LONGEST_QUOTE) }),
            value!(vec![7; 10 * LONGEST_QUOTE]),
        ] {
            let told = quoted(&long);
            let told = told.as_str().expect("a text");
            assert!(
                told.ends_with('…') && told.len() > LONGEST_QUOTE - 10,
                "{told}"
            );
            assert!(told.len() < LONGEST_QUOTE + 10, "{} bytes", told.len());
            let whole = long
                .as_str()
                .map_or_else(|| long.to_string(), str::to_owned);
            assert!(whole.starts_with(told.trim_end_matches('…')), "{told}");
        }
    }
}

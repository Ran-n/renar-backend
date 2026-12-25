/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.329620
+ Revised: 	2026/12/25 20:06:20.473702
*/

//! Why a request isn't answered as asked.

use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::response::Response;
use renar_platform_database::{Failure, Kind};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::Asked;
use crate::answer::{detail, plain, retry_after, set};

/// The answer while the database can't keep up: trying again may work.
pub const BUSY: &str = "The server is busy, please try again";
const STALE: &str = "Temporary server error, please retry";
const UNSTORABLE: &str =
    "A value in the request is out of range or otherwise unstorable for its field";

/// A field that can't be used, in the form pydantic tells it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    #[serde(rename = "type")]
    kind: &'static str,
    loc: Vec<Value>,
    msg: String,
    input: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    ctx: Option<Map<String, Value>>,
}

impl Problem {
    /// A problem of `kind` with what was given as `input`. Where it is comes from whoever read it.
    #[must_use]
    pub fn new(kind: &'static str, msg: impl Into<String>, input: Value) -> Self {
        Self {
            kind,
            loc: Vec::new(),
            msg: msg.into(),
            input,
            ctx: None,
        }
    }

    /// A value a rule of the server's own refuses.
    #[must_use]
    pub fn refused(reason: &str, input: Value) -> Self {
        Self::new("value_error", format!("Value error, {reason}"), input).with("error", json!({}))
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
    /// The request can't be used.
    Invalid(Vec<Problem>),
    /// The database failed.
    Database(Failure),
    /// A bug, or something of the server's own that is missing. The text is for the log only.
    Crash(String),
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
            Self::Invalid(problems) => {
                let body = json!({ "detail": problems }).to_string();
                Ok(plain(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "application/json",
                    body,
                ))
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

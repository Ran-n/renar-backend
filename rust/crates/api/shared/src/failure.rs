/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.329620
+ Revised: 	2026/12/25 14:35:50.329620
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
    /// A problem of `kind` with what was given as `input`, about the body as a whole.
    #[must_use]
    pub fn new(kind: &'static str, msg: impl Into<String>, input: Value) -> Self {
        Self {
            kind,
            loc: vec![json!("body")],
            msg: msg.into(),
            input,
            ctx: None,
        }
    }

    /// The same about one part of the body: a field's name, or a position.
    #[must_use]
    pub fn at(mut self, place: impl Into<Value>) -> Self {
        self.loc.push(place.into());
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
    /// Nobody is signed in, or not any more.
    SignedOut(&'static str),
    /// Too many tries: the reason, and the seconds to wait.
    Throttled(&'static str, i64),
    /// The body can't be used.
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

impl From<Problem> for ApiError {
    fn from(problem: Problem) -> Self {
        Self::Invalid(vec![problem])
    }
}

impl ApiError {
    /// The answer, with what the log should know of it. `route` is the route's template.
    pub(crate) fn answer(self, asked: &Asked, route: &str) -> Result<Response, Crashed> {
        match self {
            Self::Refused(status, reason) => Ok(detail(status, reason)),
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

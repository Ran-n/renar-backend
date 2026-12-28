/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.596455
+ Revised: 	2026/12/28 04:43:51.989694
*/

//! Reading a JSON body the way `FastAPI` does, down to what it says of one that isn't JSON.

mod reader;
#[cfg(test)]
mod tests;
mod text;

use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use serde_json::{Value, json};

pub(crate) use reader::parse;

use crate::{ApiError, Call, Fields, Problem, aside};

/// The answer to a body that can't even be looked at.
pub(crate) const UNREADABLE: &str = "There was an error parsing the body";
const BYTE_ORDER_MARK: char = '\u{FEFF}';
/// A longer body is read away from the threads that answer requests.
const LONG: usize = 64 * 1024;

/// Why a text isn't JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Broken {
    /// What Python's reader says, and the character it says it of.
    At(&'static str, usize),
    /// It is nested deeper than anything real.
    TooDeep,
    /// It has more values than anything real.
    TooMany,
}

/// Whether a `Content-Type` says JSON: `application/json`, or `application/…+json`.
fn is_json(content_type: &str) -> bool {
    let kind = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let subtype = kind.strip_prefix("application/");
    subtype.is_some_and(|subtype| subtype == "json" || subtype.ends_with("+json"))
}

/// A JSON body as it came: read, but not looked into. A route first asks who is signed in, as the
/// Python server does: that refusal comes before those of the fields.
pub struct Sent(Option<Value>);

impl Sent {
    /// The body's fields.
    #[must_use]
    pub fn fields(self) -> Fields {
        Fields::of_body(self.0)
    }

    /// The body's fields, unless there was no body or it was null.
    #[must_use]
    pub fn optional_fields(self) -> Option<Fields> {
        let body = self.0.filter(|body| !body.is_null());
        body.map(|body| Fields::of_body(Some(body)))
    }
}

fn read(body: &[u8]) -> Result<Value, ApiError> {
    let unreadable = || ApiError::Refused(StatusCode::BAD_REQUEST, UNREADABLE);
    let text = std::str::from_utf8(body).map_err(|_| unreadable())?;
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
    parse(text).map_err(|broken| match broken {
        Broken::TooDeep | Broken::TooMany => unreadable(),
        Broken::At(what, place) => {
            let problem = Problem::new("json_invalid", "JSON decode error", json!({}));
            let problem = problem.with("error", what).under(place).under("body");
            ApiError::Invalid(vec![problem])
        }
    })
}

impl Call {
    /// The body's JSON. One sent under another type is a text, which no route takes.
    ///
    /// # Errors
    ///
    /// When it isn't JSON.
    pub async fn json(&mut self) -> Result<Sent, ApiError> {
        let body = self.body().await?;
        if body.is_empty() {
            return Ok(Sent(None));
        }
        if !is_json(&self.asked.header(CONTENT_TYPE).unwrap_or_default()) {
            let text = String::from_utf8_lossy(&body).into_owned();
            return Ok(Sent(Some(Value::String(text))));
        }
        let read = if body.len() > LONG {
            // The place goes along: the reading goes on when whoever waits for it is gone.
            let place = self.place.clone();
            aside(move || {
                let read = read(&body);
                drop((body, place));
                read
            })
            .await?
        } else {
            read(&body)
        };
        read.map(|body| Sent(Some(body)))
    }
}

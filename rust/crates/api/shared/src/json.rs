/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.596455
+ Revised: 	2026/12/25 14:35:50.596455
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

use crate::{ApiError, Call, Problem};

/// The answer to a body that can't even be looked at.
pub(crate) const UNREADABLE: &str = "There was an error parsing the body";
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// Why a text isn't JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Broken {
    /// What Python's reader says, and the character it says it of.
    At(&'static str, usize),
    /// It is nested deeper than anything real.
    TooDeep,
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

impl Call {
    /// The body's JSON. One sent under another type is a text, which no route takes.
    ///
    /// # Errors
    ///
    /// When there is no body or it isn't JSON.
    pub async fn json(&mut self) -> Result<Value, ApiError> {
        let body = self.body().await?;
        if body.is_empty() {
            return Err(Problem::new("missing", "Field required", Value::Null).into());
        }
        let unreadable = || ApiError::Refused(StatusCode::BAD_REQUEST, UNREADABLE);
        if !is_json(&self.asked.header(CONTENT_TYPE).unwrap_or_default()) {
            return Ok(Value::String(String::from_utf8_lossy(&body).into_owned()));
        }
        let text = std::str::from_utf8(&body).map_err(|_| unreadable())?;
        let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
        parse(text).map_err(|broken| match broken {
            Broken::TooDeep => unreadable(),
            Broken::At(what, place) => {
                let problem = Problem::new("json_invalid", "JSON decode error", json!({}));
                problem.at(place).with("error", what).into()
            }
        })
    }
}

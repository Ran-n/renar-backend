/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.457219
+ Revised: 	2026/12/25 14:35:50.457219
*/

//! Forms, sent as a query-like text or in parts. A field left empty counts as missing, and the
//! last of two with one name wins, as in the Python server.

use std::collections::HashMap;
use std::convert::Infallible;

use axum::body::Bytes;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use futures_util::stream;
use multer::Multipart;
use percent_encoding::percent_decode;
use serde_json::Value;

use crate::asked::latin1;
use crate::{ApiError, Call, Problem};

const NO_BOUNDARY: &str = "Missing boundary in multipart.";

/// The fields of a form being read.
#[derive(Debug, Default)]
pub struct Form {
    fields: HashMap<String, String>,
    problems: Vec<Problem>,
}

impl Call {
    /// The body's form; an empty one when the body is of another type.
    ///
    /// # Errors
    ///
    /// When it is in parts that can't be told apart.
    pub async fn form(&mut self) -> Result<Form, ApiError> {
        let content_type = self.asked.header(CONTENT_TYPE).unwrap_or_default();
        let kind = content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let body = self.body().await?;
        let fields = match kind.as_str() {
            "application/x-www-form-urlencoded" => pairs(&body),
            "multipart/form-data" => parts(&content_type, body).await?,
            _ => HashMap::new(),
        };
        Ok(Form {
            fields,
            problems: Vec::new(),
        })
    }
}

/// `a=1&b=2`. Bytes sent as they are count as Latin-1, and percent-encoded ones as UTF-8.
fn pairs(body: &[u8]) -> HashMap<String, String> {
    let read = |part: &[u8]| {
        let spaced = latin1(part).replace('+', " ");
        percent_decode(spaced.as_bytes())
            .decode_utf8_lossy()
            .into_owned()
    };
    let pair = |pair: &[u8]| {
        let middle = pair
            .iter()
            .position(|byte| *byte == b'=')
            .unwrap_or(pair.len());
        (
            read(&pair[..middle]),
            read(pair.get(middle + 1..).unwrap_or_default()),
        )
    };
    body.split(|byte| *byte == b'&').map(pair).collect()
}

async fn parts(content_type: &str, body: Bytes) -> Result<HashMap<String, String>, ApiError> {
    let refused = |reason| ApiError::Refused(StatusCode::BAD_REQUEST, reason);
    let boundary = multer::parse_boundary(content_type).map_err(|_| refused(NO_BOUNDARY))?;
    let broken = |error: multer::Error| {
        tracing::info!("a form in parts can't be read: {error}");
        refused(crate::json::UNREADABLE)
    };
    let mut parts = Multipart::new(stream::iter([Ok::<_, Infallible>(body)]), boundary);
    let mut fields = HashMap::new();
    while let Some(part) = parts.next_field().await.map_err(broken)? {
        // A file is no text, so a text field sent as one is missing.
        let is_file = part.file_name().is_some();
        let name = part.name().unwrap_or_default().to_owned();
        let value = part.bytes().await.map_err(broken)?;
        if !is_file {
            fields.insert(name, String::from_utf8_lossy(&value).into_owned());
        }
    }
    Ok(fields)
}

impl Form {
    /// A field, if it was filled in.
    #[must_use]
    pub fn optional(&self, name: &str) -> Option<&str> {
        self.fields
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    /// Notes a problem with a field.
    pub fn refuse(&mut self, problem: Problem) {
        self.problems.push(problem);
    }

    /// A field that must be filled in. An empty text stands in for a missing one, until
    /// [`Form::finish`].
    pub fn required(&mut self, name: &'static str) -> String {
        let given = self.optional(name).map(str::to_owned);
        given.unwrap_or_else(|| {
            self.refuse(Problem::new("missing", "Field required", Value::Null).at(name));
            String::new()
        })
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

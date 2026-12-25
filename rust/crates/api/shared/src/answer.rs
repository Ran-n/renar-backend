/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.751327
+ Revised: 	2026/12/25 14:35:49.751327
*/

//! Making answers.

use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, HeaderName, RETRY_AFTER};
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use serde::Serialize;

use crate::ApiError;

/// What a route gives.
pub type Answer = Result<Response, ApiError>;

/// An answer with a body of one type.
pub(crate) fn plain(status: StatusCode, kind: &'static str, body: impl Into<Body>) -> Response {
    let mut response = Response::new(body.into());
    *response.status_mut() = status;
    set(&mut response, CONTENT_TYPE, kind);
    response
}

/// An answer in JSON, written like the Python server's: no spaces, letters as they are.
///
/// # Errors
///
/// When it has no JSON form, which is a bug.
pub fn json(status: StatusCode, body: &impl Serialize) -> Answer {
    let written = serde_json::to_vec(body).map_err(|error| ApiError::Crash(error.to_string()))?;
    Ok(plain(status, "application/json", written))
}

/// `{"detail": …}`, the form of every refusal.
pub(crate) fn detail(status: StatusCode, detail: &str) -> Response {
    let body = serde_json::json!({ "detail": detail }).to_string();
    plain(status, "application/json", body)
}

pub(crate) fn set(response: &mut Response, name: HeaderName, value: &'static str) {
    response
        .headers_mut()
        .insert(name, HeaderValue::from_static(value));
}

/// Tells the client how many seconds to wait.
#[must_use]
pub fn retry_after(mut response: Response, seconds: i64) -> Response {
    response
        .headers_mut()
        .insert(RETRY_AFTER, HeaderValue::from(seconds));
    response
}

/// The answer to one request too many.
pub(crate) fn too_many(seconds: i64) -> Response {
    retry_after(
        detail(StatusCode::TOO_MANY_REQUESTS, "Too many requests"),
        seconds,
    )
}

pub(crate) fn not_found() -> Response {
    detail(StatusCode::NOT_FOUND, "Not Found")
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.751327
+ Revised: 	2026/12/28 04:43:51.418865
*/

//! Making answers.

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderName, LOCATION, RETRY_AFTER};
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use serde::Serialize;

use crate::ApiError;
use crate::routes::quoted;

/// What a route gives.
pub type Answer = Result<Response, ApiError>;

/// An answer with a body of one type.
pub fn plain(status: StatusCode, kind: &'static str, body: impl Into<Body>) -> Response {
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

/// An answer without a body. It says JSON all the same, as every such answer of the Python server
/// does where the route itself doesn't make the answer.
#[must_use]
pub fn empty() -> Response {
    plain(StatusCode::NO_CONTENT, "application/json", Body::empty())
}

/// An answer without a body that says no type either, for the few routes that answer so.
#[must_use]
pub fn bare() -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response
}

/// A web page that no one keeps.
#[must_use]
pub fn page(html: String) -> Response {
    let mut response = plain(StatusCode::OK, "text/html; charset=utf-8", html);
    set(&mut response, CACHE_CONTROL, "no-store");
    response
}

/// Sends a browser on to another page, which it asks for with `GET`.
#[must_use]
pub fn see_other(address: &str) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::SEE_OTHER;
    // What can't be in an address is percent-encoded, so this is always a header.
    if let Ok(address) = HeaderValue::from_str(&quoted(address)) {
        response.headers_mut().insert(LOCATION, address);
    }
    response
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

/// Tells everyone on the way to keep no copy of an answer.
#[must_use]
pub fn not_kept(mut response: Response) -> Response {
    set(&mut response, CACHE_CONTROL, "no-store");
    response
}

/// Tells the client how many seconds to wait.
#[must_use]
pub fn retry_after(mut response: Response, seconds: i64) -> Response {
    response
        .headers_mut()
        .insert(RETRY_AFTER, HeaderValue::from(seconds));
    response
}

/// What one request too many is told.
pub(crate) const TOO_MANY: &str = "Too many requests";

/// The answer to one request too many.
pub(crate) fn too_many(seconds: i64) -> Response {
    retry_after(detail(StatusCode::TOO_MANY_REQUESTS, TOO_MANY), seconds)
}

pub(crate) fn not_found() -> Response {
    detail(StatusCode::NOT_FOUND, "Not Found")
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.143654
+ Revised: 	2026/12/28 04:43:51.695069
*/

//! Which other origins' pages may read the answers (CORS). Those of the panel are for its own pages
//! only: a browser would send its cookie along, so a script of the web app could read them.

use axum::http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_MAX_AGE,
    ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD, HeaderValue, ORIGIN, VARY,
};
use axum::http::{Method, StatusCode};
use axum::response::Response;

use crate::answer::{plain, set};
use crate::headers::is_admin;
use crate::{App, Asked};

const ALLOWED_METHODS: &str = "GET, POST, PUT, PATCH, DELETE";
const ALLOWED_HEADERS: &str =
    "Accept, Accept-Language, Authorization, Content-Language, Content-Type, X-UTC-Offset";
/// Headers of answers that a page may read.
const EXPOSED: &str = "X-Page-Size, X-Catalog-Partial";
const PREFLIGHT_VARY: &str = "Origin, Access-Control-Request-Method, \
    Access-Control-Request-Headers, Access-Control-Request-Private-Network";

/// The origin a request names, if its pages may read the answers.
fn allowed(app: &App, asked: &Asked) -> Option<HeaderValue> {
    let origin = asked.header(ORIGIN)?;
    let listed = app.settings.cors_origins.contains(&origin);
    asked.headers.get(ORIGIN).filter(|_| listed).cloned()
}

/// The answer to a browser asking beforehand whether it may send a request. For the panel there is
/// none: it is a request like any other, for a method no route has.
pub(crate) fn preflight(app: &App, asked: &Asked) -> Option<Response> {
    if asked.method != Method::OPTIONS
        || !asked.headers.contains_key(ORIGIN)
        || is_admin(app, &asked.path)
    {
        return None;
    }
    let method = asked.header(ACCESS_CONTROL_REQUEST_METHOD)?;
    let origin = allowed(app, asked);
    let headers = asked
        .header(ACCESS_CONTROL_REQUEST_HEADERS)
        .unwrap_or_default();
    let known = |name: &str| {
        ALLOWED_HEADERS
            .split(", ")
            .any(|header| header.eq_ignore_ascii_case(name.trim()))
    };
    let private = asked.header("access-control-request-private-network");
    let checks = [
        ("origin", origin.is_some()),
        (
            "method",
            ALLOWED_METHODS.split(", ").any(|known| known == method),
        ),
        (
            "headers",
            headers.is_empty() || headers.split(',').all(known),
        ),
        ("private-network", private.as_deref() != Some("true")),
    ];
    let failed: Vec<_> = checks
        .iter()
        .filter(|(_, fine)| !fine)
        .map(|(name, _)| *name)
        .collect();
    let mut response = verdict(&failed);
    allow(&mut response, origin);
    Some(response)
}

/// What is allowed, and what of the request isn't.
fn verdict(failed: &[&str]) -> Response {
    let (status, body) = if failed.is_empty() {
        (StatusCode::OK, "OK".to_owned())
    } else {
        (
            StatusCode::BAD_REQUEST,
            format!("Disallowed CORS {}", failed.join(", ")),
        )
    };
    let mut response = plain(status, "text/plain; charset=utf-8", body);
    set(&mut response, VARY, PREFLIGHT_VARY);
    set(&mut response, ACCESS_CONTROL_ALLOW_CREDENTIALS, "true");
    set(&mut response, ACCESS_CONTROL_MAX_AGE, "600");
    set(&mut response, ACCESS_CONTROL_ALLOW_METHODS, ALLOWED_METHODS);
    set(&mut response, ACCESS_CONTROL_ALLOW_HEADERS, ALLOWED_HEADERS);
    response
}

fn allow(response: &mut Response, origin: Option<HeaderValue>) {
    if let Some(origin) = origin {
        response
            .headers_mut()
            .insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
}

/// Adds what a browser needs to let a page read the answer.
pub(crate) fn share(app: &App, asked: &Asked, response: &mut Response) {
    set(response, VARY, "Origin");
    if asked.headers.contains_key(ORIGIN) && !is_admin(app, &asked.path) {
        set(response, ACCESS_CONTROL_ALLOW_CREDENTIALS, "true");
        set(response, ACCESS_CONTROL_EXPOSE_HEADERS, EXPOSED);
        allow(response, allowed(app, asked));
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.043195
+ Revised: 	2026/12/25 14:35:51.043195
*/

//! Refuses what a page of another site makes a browser send.
//!
//! The app signs in with a token no browser sends on its own, so this is a second wall. The panel
//! signs in with a cookie, so there only its own pages count, not the web app's.

use axum::http::header::ORIGIN;
use axum::http::{Method, StatusCode};
use axum::response::Response;

use crate::answer::detail;
use crate::headers::is_admin;
use crate::{App, Asked};

/// The refusal of a change asked for by a page of another site.
pub(crate) fn foreign_origin(app: &App, asked: &Asked) -> Option<Response> {
    let changes = [Method::POST, Method::PUT, Method::PATCH, Method::DELETE];
    let origin = asked.header(ORIGIN).filter(|origin| !origin.is_empty())?;
    if !changes.contains(&asked.method) {
        return None;
    }
    let own = format!("{}://{}", app.request_scheme(asked), asked.host());
    let listed = !is_admin(app, &asked.path) && app.settings.cors_origins.contains(&origin);
    if origin == own || listed {
        return None;
    }
    let (method, path) = (&asked.method, &asked.path);
    tracing::warn!(
        "blocked {method} {path}: Origin {origin:?} is neither {own} nor in CORS_ORIGINS"
    );
    Some(detail(StatusCode::FORBIDDEN, "Origin not allowed"))
}

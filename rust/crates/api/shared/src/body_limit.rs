/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.941363
+ Revised: 	2026/12/25 18:17:06.151934
*/

//! How long a body may be. It is known before anyone looks at who is sending it.

use axum::http::StatusCode;
use axum::http::header::CONTENT_LENGTH;
use axum::response::Response;

use crate::answer::detail;
use crate::headers::is_admin;
use crate::{App, Asked};

/// The largest ordinary body: a profile with two pictures of 8 MB each.
const ORDINARY: usize = 20 * 1024 * 1024;
/// An import's archive or an app package for the panel, from someone signed in.
const UPLOAD: usize = 210 * 1024 * 1024;

/// The longest body this request may have, or its refusal when it announces a longer one.
pub(crate) fn body_limit(app: &App, asked: &Asked) -> Result<usize, Response> {
    let may_upload = match asked.path.as_str() {
        "/import" => app.token_user(asked).is_some(),
        path => is_admin(app, path) && app.may_upload_to_panel(asked),
    };
    let limit = if may_upload { UPLOAD } else { ORDINARY };
    let announced = asked
        .header(CONTENT_LENGTH)
        .and_then(|length| length.parse::<u64>().ok());
    let limit_u64 = u64::try_from(limit).unwrap_or(u64::MAX);
    if announced.is_some_and(|length| length > limit_u64) {
        tracing::warn!(
            "{} {} refused: body over {limit} bytes",
            asked.method,
            asked.path
        );
        return Err(detail(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Request body too large",
        ));
    }
    Ok(limit)
}

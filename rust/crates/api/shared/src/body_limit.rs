/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.941363
+ Revised: 	2026/12/25 20:57:15.640191
*/

//! How long a body may be. It is known before anyone looks at who is sending it.

use axum::http::StatusCode;
use axum::http::header::CONTENT_LENGTH;

use crate::asked::TOO_LARGE;
use crate::{ApiError, App, Asked, Route};

/// The largest ordinary body, 1 MB. The longest text a route takes is a review of 10,000
/// characters.
pub(crate) const ORDINARY: usize = 1024 * 1024;
/// The largest body that carries pictures: a profile with two of 8 MB each.
pub const PICTURES: usize = 20 * 1024 * 1024;
/// The largest body that carries a file of 200 MB: an import's archive, or an app package.
pub const FILES: usize = 210 * 1024 * 1024;

/// Whether whoever asks may send a long body, by what can be told without the database.
pub type MaySend = fn(&App, &Asked) -> bool;

/// What a route takes beyond an ordinary body.
#[derive(Clone, Copy)]
pub(crate) struct LongBodies {
    pub(crate) most: usize,
    pub(crate) may: MaySend,
}

fn announced(asked: &Asked) -> usize {
    let length = asked.header(CONTENT_LENGTH);
    let length = length.and_then(|length| length.parse::<u64>().ok());
    usize::try_from(length.unwrap_or_default()).unwrap_or(usize::MAX)
}

/// The longest body this request may have, or its refusal when it announces a longer one.
pub(crate) fn body_limit(app: &App, asked: &Asked, route: &Route) -> Result<usize, ApiError> {
    let long = route.long_bodies.filter(|long| (long.may)(app, asked));
    let limit = long.map_or(ORDINARY, |long| long.most);
    if announced(asked) > limit {
        let (method, path) = (&asked.method, &asked.path);
        tracing::warn!("{method} {path} refused: body over {limit} bytes");
        return Err(ApiError::Refused(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE));
    }
    Ok(limit)
}

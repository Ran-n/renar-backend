/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.941363
+ Revised: 	2026/12/25 20:36:52.123296
*/

//! How long a body may be. It is known before anyone looks at who is sending it.

use axum::http::StatusCode;
use axum::http::header::CONTENT_LENGTH;

use crate::asked::TOO_LARGE;
use crate::{ApiError, App, Asked, Route};

/// The largest ordinary body, 1 MB. The longest text a route takes is a review of 10,000
/// characters.
const ORDINARY: usize = 1024 * 1024;
/// The largest body that carries pictures: a profile with two of 8 MB each.
pub const PICTURES: usize = 20 * 1024 * 1024;

/// Whether whoever asks may send a long body, by what can be told without the database; else what
/// they are refused with.
pub type MaySend = fn(&App, &Asked) -> Result<(), ApiError>;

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
    let announced = announced(asked);
    let limit = match route.long_bodies {
        None => ORDINARY,
        Some(LongBodies { most, may }) => match may(app, asked) {
            Ok(()) => most,
            // Said here, since the body that comes with it is never read: an app whose session
            // ended must learn that, and not that its picture is too large.
            Err(refusal) if (ORDINARY + 1..=most).contains(&announced) => return Err(refusal),
            Err(_) => ORDINARY,
        },
    };
    if announced > limit {
        let (method, path) = (&asked.method, &asked.path);
        tracing::warn!("{method} {path} refused: body over {limit} bytes");
        return Err(ApiError::Refused(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE));
    }
    Ok(limit)
}

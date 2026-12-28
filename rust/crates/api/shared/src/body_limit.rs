/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.941363
+ Revised: 	2026/12/28 04:43:51.628263
*/

//! How long a body may be, known before any of it is read.
//!
//! A long one that is written to the disk as it comes needs little memory. One with pictures is read
//! into memory, so its sender must be signed in by the database's word, and there is room for a few.

use std::sync::Arc;

use axum::http::StatusCode;
use axum::http::header::CONTENT_LENGTH;
use http_body::SizeHint;

use crate::asked::TOO_LARGE;
use crate::places::Place;
use crate::{ApiError, App, Asked, Route};

/// The largest ordinary body, 1 MB. The longest text a route takes is a review of 10,000
/// characters.
pub(crate) const ORDINARY: usize = 1024 * 1024;
/// The largest body that carries pictures: a profile with two of 8 MB each.
const PICTURES: usize = 20 * 1024 * 1024;
/// The largest body that carries a file of 200 MB: an import's archive, or an app package.
pub const FILES: usize = 210 * 1024 * 1024;
/// What whoever finds no room is told to wait, in seconds: about what one picture takes.
pub(crate) const COME_BACK_S: i64 = 5;

/// Whether whoever asks may send a file, by what can be told without the database.
pub type MaySend = fn(&App, &Asked) -> bool;

/// What a route takes beyond an ordinary body.
#[derive(Clone, Copy)]
pub(crate) enum LongBodies {
    /// Pictures, read into memory.
    Pictures,
    /// A file, written to the disk as it comes: how long, and from whom. The route asks the
    /// database who it is before it reads.
    File { most: usize, may: MaySend },
}

/// What a request may bring.
pub(crate) struct Allowed {
    /// Its longest body.
    pub(crate) limit: usize,
    /// Its place among the long bodies in memory, held until the request is over.
    pub(crate) place: Option<Arc<Place>>,
}

impl Allowed {
    const fn up_to(limit: usize) -> Self {
        Self { limit, place: None }
    }
}

/// The length a request gives its body, if it gives one.
fn announced(asked: &Asked) -> Option<usize> {
    let length = asked.header(CONTENT_LENGTH)?.parse::<u64>().ok()?;
    Some(usize::try_from(length).unwrap_or(usize::MAX))
}

/// What this request may bring to a route.
///
/// # Errors
///
/// Its refusal: it announces too long a body, or it has a long one and its sender isn't signed in
/// or there is no room.
pub(crate) async fn allowed(
    app: &App,
    (asked, body): (&Asked, SizeHint),
    route: &Route,
) -> Result<Allowed, ApiError> {
    let limit = match route.long_bodies {
        Some(LongBodies::Pictures) if app.token_user(asked).is_some() => PICTURES,
        Some(LongBodies::File { most, may }) if may(app, asked) => most,
        _ => ORDINARY,
    };
    let length = announced(asked);
    if length.is_some_and(|length| length > limit) {
        let (method, path) = (&asked.method, &asked.path);
        tracing::warn!("{method} {path} refused: body over {limit} bytes");
        return Err(ApiError::Refused(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE));
    }
    if limit != PICTURES {
        return Ok(Allowed::up_to(limit));
    }
    // One of no announced length may turn out to be long.
    if body.upper() == Some(0) || length.is_some_and(|length| length <= ORDINARY) {
        return Ok(Allowed::up_to(ORDINARY));
    }
    let (_, account) = app.signed_in(asked).await?;
    let place = app.long_bodies.take(account.id).ok_or_else(|| {
        let id = account.id;
        tracing::warn!("a long body of account {id} is refused: no room for another");
        ApiError::Busy(COME_BACK_S)
    })?;
    Ok(Allowed {
        limit,
        place: Some(Arc::new(place)),
    })
}

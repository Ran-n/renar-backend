/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.898187
+ Revised: 	2026/12/25 15:41:04.410162
*/

//! What a route leaves unread of a request.
//!
//! A refusal often comes before the body is looked at: nobody is signed in, or there is no such
//! path. Letting go of the rest would make the web server hang up on a caller who is still
//! sending, and the caller would see a broken connection instead of the refusal.

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes};
use http_body::{Body as HttpBody, Frame, SizeHint};
use http_body_util::{BodyExt, Limited};
use tokio::time::timeout;

/// As much as the longest ordinary body.
const MOST: usize = 20 * 1024 * 1024;
const LONGEST: Duration = Duration::from_secs(30);

/// A body that is read to its end, and thrown away, after whoever had it lets go of it.
struct Finished(Body);

/// The same body, whose rest is read when nobody else does.
pub(crate) fn read_to_the_end(body: Body) -> Body {
    if body.is_end_stream() {
        body
    } else {
        Body::new(Finished(body))
    }
}

impl HttpBody for Finished {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.0).poll_frame(context)
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.0.size_hint()
    }
}

/// Reads and forgets, piece by piece.
async fn throw_away(body: Body) {
    let mut rest = Limited::new(body, MOST);
    while let Some(Ok(_)) = rest.frame().await {}
}

impl Drop for Finished {
    fn drop(&mut self) {
        let rest = std::mem::take(&mut self.0);
        if !rest.is_end_stream() {
            tokio::spawn(timeout(LONGEST, throw_away(rest)));
        }
    }
}

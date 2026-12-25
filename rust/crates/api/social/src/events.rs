/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.971477
+ Revised: 	2026/12/25 17:08:54.343835
*/

//! `GET /events`: a stream that tells every open app of an account that something about it
//! changed, so a change on one device reaches the others at once.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::Response;
use futures_util::stream;
use renar_api_shared::{Answer, ApiError, App, Asked, Call, Route};
use tokio::sync::mpsc::Receiver;
use tokio::time::{Instant, timeout};

/// Open streams of one account: one for each signed-in device is the normal case.
const MOST_STREAMS: usize = 10;
const PACE: Pace = Pace {
    // Keeps proxies from closing a quiet connection.
    heartbeat: Duration::from_secs(25),
    // A stream stays open for hours: a ban, a new password or a deleted account must end it.
    recheck: Duration::from_mins(5),
};
const HEARTBEAT: &str = ": heartbeat\n\n";

/// How often a stream speaks and looks at its session again.
#[derive(Clone, Copy)]
struct Pace {
    heartbeat: Duration,
    recheck: Duration,
}

/// Whether the session a stream was opened with still holds.
trait Session: Send + 'static {
    fn holds(&self) -> impl Future<Output = bool> + Send;
}

struct SignedIn {
    app: App,
    asked: std::sync::Arc<Asked>,
}

impl Session for SignedIn {
    async fn holds(&self) -> bool {
        let found = self.app.signed_in(&self.asked).await;
        if let Err(error) = &found {
            tracing::info!("event stream ended: its session is no longer valid ({error:?})");
        }
        found.is_ok()
    }
}

/// An open stream.
struct Open<S> {
    told: Receiver<&'static str>,
    session: S,
    pace: Pace,
    recheck_at: Instant,
}

impl<S: Session> Open<S> {
    /// The next piece of the stream; none ends it. The session is looked at before every wait, so
    /// a stream busy with events ends on time too.
    async fn next(mut self) -> Option<(Result<String, Infallible>, Self)> {
        if Instant::now() >= self.recheck_at {
            if !self.session.holds().await {
                return None;
            }
            self.recheck_at = Instant::now() + self.pace.recheck;
        }
        let piece = match timeout(self.pace.heartbeat, self.told.recv()).await {
            Ok(event) => format!("event: {}\ndata: {{}}\n\n", event?),
            Err(_) => HEARTBEAT.to_owned(),
        };
        Some((Ok(piece), self))
    }
}

/// The stream of what is told on a channel while a session holds. Letting go of it closes the
/// channel, which frees its place among the account's.
fn body(told: Receiver<&'static str>, session: impl Session, pace: Pace) -> Body {
    let open = Open {
        told,
        session,
        pace,
        recheck_at: Instant::now() + pace.recheck,
    };
    Body::from_stream(stream::unfold(open, Open::next))
}

/// A request that names no token at all is refused without saying how to sign in.
fn check_bearer(asked: &Asked) -> Result<(), ApiError> {
    let header = asked.header(AUTHORIZATION).unwrap_or_default();
    let (scheme, token) = header.split_once(' ').unwrap_or((&header, ""));
    if scheme.eq_ignore_ascii_case("bearer") && !token.is_empty() {
        Ok(())
    } else {
        let status = StatusCode::UNAUTHORIZED;
        Err(ApiError::Refused(status, "Not authenticated"))
    }
}

async fn open(call: Call) -> Answer {
    check_bearer(&call.asked)?;
    // The transaction is let go at once: a stream may stay open for hours.
    let (_, account) = call.app.signed_in(&call.asked).await?;
    let told = call.app.events.listen(account.id, MOST_STREAMS);
    let told = told.ok_or(ApiError::Refused(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many open event streams",
    ))?;
    let session = SignedIn {
        app: call.app,
        asked: call.asked,
    };
    let mut response = Response::new(body(told, session, PACE));
    let kind = HeaderValue::from_static("text/event-stream; charset=utf-8");
    response.headers_mut().insert(CONTENT_TYPE, kind);
    Ok(response)
}

/// The route of the stream.
pub fn routes() -> Vec<Route> {
    vec![Route::new(Method::GET, "/events", open)]
}

#[cfg(test)]
mod tests;

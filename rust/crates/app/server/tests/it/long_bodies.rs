/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:57:56.689938
+ Revised: 	2026/12/28 04:43:55.415583
*/

//! Bodies with pictures, which are read into memory: whose are read, how many at once, and for how
//! long.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::Method;
use axum::response::Response;
use chrono::{TimeDelta, Utc};
use futures_util::stream;
use renar_model_auth::access_token;
use tokio::time::timeout;

use crate::around::nobody;
use crate::inside::{Inside, whole};
use crate::running::KEY;

const FROM: &str = "203.0.113.9";
const MB: usize = 1024 * 1024;
const PROFILE: &str = "/auth/profile";

fn token(id: i32) -> String {
    access_token(id, KEY, (Utc::now(), 5))
}

/// A change with a body of so many bytes, as it announces them.
fn change((path, token): (&str, &str), length: usize, body: Body) -> Request {
    let request = Request::patch(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("content-length", length);
    request.body(body).expect("a request")
}

/// A body that never comes.
fn silence() -> Body {
    Body::from_stream(stream::pending::<Result<Bytes, Infallible>>())
}

fn picture(length: usize) -> Body {
    Body::from(format!(r#"{{"avatar_b64":"{}"}}"#, "A".repeat(length - 17)))
}

/// Asks until the server waits for the body, and gives the request that waits.
macro_rules! coming_in {
    ($inside:expr, $id:expr) => {{
        let request = change((PROFILE, &token($id)), 2 * MB, silence());
        let mut asked = Box::pin($inside.ask(FROM, request));
        let answered = timeout(Duration::from_secs(1), &mut asked).await;
        assert!(answered.is_err(), "it is answered without its body");
        asked
    }};
}

async fn assert_no_room(answer: Response) {
    assert_eq!(answer.status(), 503);
    assert_eq!(answer.headers()["retry-after"], "5");
    let told = whole(answer).await;
    let told = String::from_utf8(told).expect("a text");
    assert!(told.starts_with(r#"{"detail":""#), "{told}");
}

/// A token is good for days by itself: only the database knows that its session ended.
#[tokio::test]
async fn a_long_body_of_an_ended_session_isnt_read() {
    let ended = "UPDATE users SET password_changed_at = now() + interval '1 minute' WHERE id = 1";
    let inside = Inside::new(nobody(), ended).await;
    for (path, id) in [(PROFILE, 1), (PROFILE, 999), ("/media/1/poster", 1)] {
        let mut request = change((path, &token(id)), 2 * MB, silence());
        if path != PROFILE {
            *request.method_mut() = Method::PUT;
        }
        let answer = timeout(Duration::from_secs(20), inside.ask(FROM, request)).await;
        let answer = answer.expect("it waits for the body");
        assert_eq!(answer.status(), 401, "{path} of {id}");
    }
    inside.bench.end().await;
}

#[tokio::test]
async fn an_account_sends_two_long_bodies_at_once_and_all_of_them_five() {
    let inside = Inside::new(nobody(), "").await;
    let first = coming_in!(inside, 1);
    let second = coming_in!(inside, 1);
    let third = change((PROFILE, &token(1)), 2 * MB, silence());
    assert_no_room(inside.ask(FROM, third).await).await;
    // One that doesn't say how long it is may be long too.
    let mut unknown = change((PROFILE, &token(1)), 0, silence());
    unknown.headers_mut().remove("content-length");
    assert_no_room(inside.ask(FROM, unknown).await).await;
    // A short one needs no room.
    let short = r#"{"language":"gl"}"#;
    let short = change((PROFILE, &token(1)), short.len(), Body::from(short));
    assert_eq!(inside.ask(FROM, short).await.status(), 200);
    let others = [
        coming_in!(inside, 2),
        coming_in!(inside, 2),
        coming_in!(inside, 3),
    ];
    let sixth = change((PROFILE, &token(4)), 2 * MB, silence());
    assert_no_room(inside.ask(FROM, sixth).await).await;
    // Whoever hangs up makes room, and so does an answer.
    drop((first, others));
    for _ in 0..2 {
        let sent = change((PROFILE, &token(1)), 2 * MB, picture(2 * MB));
        assert_eq!(inside.ask(FROM, sent).await.status(), 422);
    }
    drop(second);
    inside.bench.end().await;
}

/// Its bytes may trickle in, so that the connection is never still.
#[tokio::test]
async fn a_long_body_has_to_come_in_within_minutes() {
    let inside = Inside::new(nobody(), "").await;
    let asked = coming_in!(inside, 1);
    tokio::time::pause();
    let answer = timeout(Duration::from_mins(4), asked).await;
    tokio::time::resume();
    let answer = answer.expect("it is waited for without end");
    assert_eq!(answer.status(), 408);
    let sent = change((PROFILE, &token(1)), 2 * MB, picture(2 * MB));
    assert_eq!(
        inside.ask(FROM, sent).await.status(),
        422,
        "it left its room"
    );
    inside.bench.end().await;
}

/// Each picture that waits to be decoded is kept in memory, a small one too.
#[tokio::test]
async fn only_a_few_pictures_of_an_account_wait_to_be_decoded() {
    let inside = Inside::new(nobody(), "").await;
    let held = inside.occupied().await;
    let small = |id: i32| {
        let body = r#"{"avatar_b64": "bm8gcGljdHVyZQ=="}"#;
        change((PROFILE, &token(id)), body.len(), Body::from(body))
    };
    let mut waiting = Vec::new();
    for _ in 0..3 {
        let mut asked = Box::pin(inside.ask(FROM, small(1)));
        let answered = timeout(Duration::from_secs(1), &mut asked).await;
        assert!(answered.is_err(), "it isn't decoded yet");
        waiting.push(asked);
    }
    assert_no_room(inside.ask(FROM, small(1)).await).await;
    drop(held);
    for asked in waiting {
        assert_eq!(asked.await.status(), 422);
    }
    assert_eq!(inside.ask(FROM, small(1)).await.status(), 422);
    inside.bench.end().await;
}

#[tokio::test]
async fn a_token_that_ran_out_opens_no_long_body() {
    let inside = Inside::new(nobody(), "").await;
    let old = access_token(1, KEY, (Utc::now() - TimeDelta::hours(1), 5));
    let answer = inside.ask(FROM, change((PROFILE, &old), 2 * MB, silence()));
    assert_eq!(answer.await.status(), 413);
    inside.bench.end().await;
}

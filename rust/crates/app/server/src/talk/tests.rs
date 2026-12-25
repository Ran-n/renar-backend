/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.850359
+ Revised: 	2026/12/25 20:36:57.092048
*/

//! The clock of these tests is made up: it jumps to the next moment anything waits for.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::response::Response;
use futures_util::stream;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::{Instant, sleep};

use super::talk;
use crate::stalled::Steady;

const LONG: usize = 1024 * 1024;

/// Says how many bytes of a body came, or that it broke off; `/long` gets a long answer, and
/// `/quiet` a word after an hour.
async fn answer(request: Request) -> Response {
    if request.uri().path() == "/long" {
        return Response::new(Body::from(vec![b'x'; LONG]));
    }
    if request.uri().path() == "/quiet" {
        let word = stream::once(async {
            sleep(Duration::from_hours(1)).await;
            Ok::<_, Infallible>("news")
        });
        return Response::new(Body::from_stream(word));
    }
    let read = to_bytes(request.into_body(), LONG).await;
    let told = read.map_or_else(|_| "broken".to_owned(), |body| body.len().to_string());
    Response::new(Body::from(told))
}

/// A caller connected to a server.
fn connected() -> DuplexStream {
    let (caller, server) = duplex(1024);
    tokio::spawn(async move { drop(talk(Steady::new(server, None), answer).await) });
    caller
}

async fn say(caller: &mut DuplexStream, words: &str) {
    caller
        .write_all(words.as_bytes())
        .await
        .expect("it is sent");
}

/// Everything until the server hangs up, and the seconds it took.
async fn rest(caller: &mut DuplexStream) -> (String, u64) {
    let (started, mut told) = (Instant::now(), Vec::new());
    caller.read_to_end(&mut told).await.expect("an end");
    let told = String::from_utf8_lossy(&told).into_owned();
    (told, started.elapsed().as_secs())
}

#[tokio::test(start_paused = true)]
async fn a_head_that_doesnt_end_and_a_caller_with_nothing_to_ask_are_let_go() {
    let mut caller = connected();
    say(&mut caller, "GET / HTTP/1.1\r\nHost: a\r\n").await;
    assert_eq!(rest(&mut caller).await, (String::new(), 30));
    let mut idle = connected();
    say(&mut idle, "GET / HTTP/1.1\r\nHost: a\r\n\r\n").await;
    let (told, seconds) = rest(&mut idle).await;
    assert!(
        told.starts_with("HTTP/1.1 200") && told.ends_with('0'),
        "{told}"
    );
    assert_eq!(seconds, 30);
}

#[tokio::test(start_paused = true)]
async fn a_body_may_come_slowly_but_not_stop() {
    let head = "POST / HTTP/1.1\r\nHost: a\r\nConnection: close\r\nContent-Length: 10\r\n\r\n";
    let mut slow = connected();
    say(&mut slow, head).await;
    for _ in 0..10 {
        sleep(Duration::from_secs(100)).await;
        say(&mut slow, "x").await;
    }
    assert!(rest(&mut slow).await.0.ends_with("10"));
    let mut stopped = connected();
    say(&mut stopped, &format!("{head}xxx")).await;
    let (told, seconds) = rest(&mut stopped).await;
    assert!(told.ends_with("broken"), "{told}");
    assert_eq!(seconds, 120);
}

#[tokio::test(start_paused = true)]
async fn an_answer_may_be_read_slowly_but_not_left() {
    let request = "GET /long HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n";
    let mut slow = connected();
    say(&mut slow, request).await;
    let (mut read, mut piece) = (0, vec![0; LONG / 8]);
    loop {
        sleep(Duration::from_secs(100)).await;
        match slow.read(&mut piece).await.expect("more") {
            0 => break,
            length => read += length,
        }
    }
    assert!(read > LONG, "{read}");
    let mut left = connected();
    say(&mut left, request).await;
    sleep(Duration::from_secs(125)).await;
    assert!(rest(&mut left).await.0.len() < LONG, "it was still sent");
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_of_events_stays_open() {
    let mut caller = connected();
    let request = "GET /quiet HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n";
    say(&mut caller, request).await;
    let (told, seconds) = rest(&mut caller).await;
    assert!(told.contains("news"), "{told}");
    assert_eq!(seconds, 60 * 60);
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:14.572785
+ Revised: 	2026/12/25 17:08:54.652052
*/

//! The live events over real connections.

use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::time::timeout;

use super::*;

const SOON: Duration = Duration::from_secs(10);
/// Long enough for an event that shouldn't come to show up.
const QUIET: Duration = Duration::from_millis(500);
const COMMENT_CHANGED: &str = "event: comment_changed\ndata: {}\n\n";

fn request(user: i32) -> String {
    format!(
        "GET /events HTTP/1.1\r\nHost: renar.test\r\nAuthorization: Bearer {}\r\n\r\n",
        token(user)
    )
}

/// What arrives until it holds `wanted`.
async fn until(stream: &mut TcpStream, wanted: &str) -> String {
    let mut got = String::new();
    let mut piece = [0; 1024];
    while !got.contains(wanted) {
        let read = timeout(SOON, stream.read(&mut piece)).await;
        let read = read.expect("in time").expect("it reads");
        assert_ne!(read, 0, "closed after {got:?}");
        got.push_str(&String::from_utf8_lossy(&piece[..read]));
    }
    got
}

/// Opens a stream and gives the head of its answer.
async fn open(server: &Running, user: i32) -> (TcpStream, String) {
    let mut stream = server.connect(request(user).as_bytes()).await;
    let head = until(&mut stream, "\r\n\r\n").await;
    (stream, head)
}

async fn is_quiet(stream: &mut TcpStream) -> bool {
    let mut piece = [0; 64];
    timeout(QUIET, stream.read(&mut piece)).await.is_err()
}

#[tokio::test]
async fn every_open_app_of_the_account_hears_of_its_change_and_nobody_else() {
    let server = server().await;
    let (mut phone, head) = open(&server, PLAIN).await;
    let (mut desktop, _) = open(&server, PLAIN).await;
    let (mut stranger, _) = open(&server, FULL).await;
    let head = head.to_lowercase();
    assert!(head.starts_with("http/1.1 200"), "{head}");
    for expected in [
        "content-type: text/event-stream; charset=utf-8",
        "x-content-type-options: nosniff",
    ] {
        assert!(head.contains(expected), "{head}");
    }
    let mine = comment(&server, PLAIN, None).await;
    for stream in [&mut phone, &mut desktop] {
        until(stream, COMMENT_CHANGED).await;
    }
    assert!(is_quiet(&mut stranger).await);
    // A reaction is told to whoever reacted, and only when it changed something.
    let like = format!("POST /comments/{mine}/like");
    assert_eq!(status(&server, FULL, &like).await, 204);
    until(&mut stranger, COMMENT_CHANGED).await;
    assert!(is_quiet(&mut phone).await);
    assert_eq!(status(&server, FULL, &like).await, 204);
    let unmade = format!("DELETE /comments/{mine}/dislike");
    assert_eq!(status(&server, FULL, &unmade).await, 204);
    assert!(is_quiet(&mut stranger).await);
    drop((phone, desktop, stranger));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_account_has_ten_streams_and_a_dropped_one_frees_its_place() {
    let server = server().await;
    let mut streams = Vec::new();
    for _ in 0..10 {
        streams.push(open(&server, PLAIN).await.0);
    }
    let refused = server.ask("GET /events", &token(PLAIN), "").await;
    assert_eq!(refused.status, 429);
    assert_eq!(read(&refused)["detail"], "Too many open event streams");
    assert!(
        refused
            .headers
            .iter()
            .all(|(name, _)| name != "retry-after")
    );
    drop(streams.pop());
    let dropped = Instant::now();
    loop {
        let (stream, head) = open(&server, PLAIN).await;
        if head.starts_with("HTTP/1.1 200") {
            streams.push(stream);
            break;
        }
        assert!(dropped.elapsed() < SOON, "the place was never freed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The server notices a closed connection by itself, long before its next heartbeat.
    assert!(dropped.elapsed() < Duration::from_secs(5));
    drop(streams);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_session_that_has_ended_opens_no_stream() {
    let server = server().await;
    for (user, expected) in [(SUSPENDED, 403), (999, 401)] {
        let refused = server.ask("GET /events", &token(user), "").await;
        assert_eq!(refused.status, expected, "{user}");
    }
    let old = token(PLAIN);
    let changed = format!(
        "UPDATE users SET password_changed_at = now() + interval '1 minute' WHERE id = {PLAIN}"
    );
    server.schema.run(&changed).await;
    assert_eq!(server.ask("GET /events", &old, "").await.status, 401);
    let empty = "GET /events HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n\
         Authorization: Basic abc\r\n\r\n";
    let refused = server.send(empty.as_bytes()).await;
    assert_eq!(refused.status, 401);
    assert!(
        refused
            .headers
            .iter()
            .all(|(name, _)| name != "www-authenticate")
    );
    server.stop().await.remove().await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.517471
+ Revised: 	2026/12/27 18:12:53.562697
*/

//! The end of the server while somebody still listens, or a task waits for its turn.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use chrono::Utc;
use renar_model_auth::access_token;
use renar_server::{listen, serve};
use renar_upkeep::tasks;
use tokio::io::AsyncReadExt;

use super::bench::Bench;
use crate::around::nobody;
use crate::running::{KEY, Running};

#[tokio::test]
async fn an_open_event_stream_doesnt_hold_it_up() {
    let server = Running::new("", &[]).await;
    let token = access_token(1, KEY, (Utc::now(), 5));
    let request = format!(
        "GET /events HTTP/1.1\r\nHost: renar.test\r\nAuthorization: Bearer {token}\r\n\r\n"
    );
    let mut stream = server.connect(request.as_bytes()).await;
    let mut head = [0; 12];
    stream.read_exact(&mut head).await.expect("an answer");
    assert_eq!(&head, b"HTTP/1.1 200");
    let asked = Instant::now();
    let schema = server.stop().await;
    let took = asked.elapsed();
    // The limit for requests under way is 5 seconds.
    assert!(took < Duration::from_secs(4), "{took:?}");
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).await.expect("a whole answer");
    assert!(rest.ends_with(b"0\r\n\r\n"), "it was cut off");
    schema.remove().await;
}

#[tokio::test]
async fn the_tasks_end_with_it() {
    let bench = Bench::new(nobody(), "").await;
    let port = listen((Ipv4Addr::LOCALHOST, 0).into(), 100).await;
    let port = (port.expect("a port"), tasks());
    let soon = tokio::time::sleep(Duration::from_millis(200));
    let started = Instant::now();
    let served = serve(bench.app.clone(), port, soon).await;
    served.expect("without a failure");
    assert!(started.elapsed() < Duration::from_secs(4));
    bench.end().await;
}

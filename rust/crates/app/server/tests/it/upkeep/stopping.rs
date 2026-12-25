/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.517471
+ Revised: 	2026/12/25 18:42:36.517471
*/

//! The end of the server while somebody still listens.

use std::time::{Duration, Instant};

use chrono::Utc;
use renar_model_auth::access_token;
use tokio::io::AsyncReadExt;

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

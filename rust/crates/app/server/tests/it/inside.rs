/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 20:01:07.096630
+ Revised: 	2026/12/25 20:36:57.449473
*/

//! The server asked without a port, so a test can let go of a request, or of an answer, at any
//! moment, and use up what the server's parts have room for.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use http_body_util::BodyExt;
use renar_api_shared::{Outside, Server, load_site_settings};
use renar_server::routes;
use tokio::time::timeout;

use crate::around::nobody;
use crate::upkeep::bench::Bench;

const MB: usize = 1024 * 1024;

struct Inside {
    bench: Bench,
    server: Server,
}

impl Inside {
    async fn new(outside: Outside, first: &str) -> Self {
        let bench = Bench::new(outside, first).await;
        let read = load_site_settings(&bench.app).await;
        read.expect("the settings");
        let server = Server::new(bench.app.clone(), routes());
        Self { bench, server }
    }

    async fn ask(&self, from: &str, request: Request) -> Response {
        let from: IpAddr = from.parse().expect("an address");
        self.server
            .answer(SocketAddr::new(from, 4711), request)
            .await
    }

    async fn get(&self, from: &str, path: &str) -> Response {
        self.ask(from, get(path)).await
    }

    /// Asks and hangs up as soon as the server has to wait for anything.
    async fn hang_up(&self, from: &str, path: &str) {
        let asked = timeout(Duration::ZERO, self.get(from, path)).await;
        assert!(asked.is_err(), "it was answered at once");
        self.bench.app.settled().await;
    }
}

fn get(path: &str) -> Request {
    Request::get(path).body(Body::empty()).expect("a request")
}

async fn whole(answer: Response) -> Vec<u8> {
    let read = answer.into_body().collect().await;
    read.expect("a whole answer").to_bytes().to_vec()
}

#[tokio::test]
async fn an_offence_is_stored_though_the_caller_hangs_up() {
    let strict = "UPDATE site_settings SET flood_ban_per_minute = 2";
    let inside = Inside::new(nobody(), strict).await;
    for _ in 0..2 {
        assert_eq!(inside.get("203.0.113.9", "/").await.status(), 200);
    }
    inside.hang_up("203.0.113.9", "/").await;
    inside.hang_up("203.0.113.10", "/.env").await;
    let bench = &inside.bench;
    bench
        .has("SELECT ip || ' ' || count FROM strikes", &["203.0.113.9 1"])
        .await;
    bench
        .has("SELECT ip FROM banned_ips", &["203.0.113.10"])
        .await;
    assert_eq!(inside.get("203.0.113.9", "/").await.status(), 429);
    inside.bench.end().await;
}

#[tokio::test]
async fn a_picture_is_read_piece_by_piece_as_it_is_sent() {
    let inside = Inside::new(nobody(), "").await;
    let mut picture = vec![7; 3 * MB];
    picture[..3].copy_from_slice(b"\xff\xd8\xff");
    let hash = inside
        .bench
        .app
        .pictures
        .store(&picture)
        .expect("it is kept");
    let mut answer = inside.get("203.0.113.9", &format!("/images/{hash}")).await;
    let headers = answer.headers();
    assert_eq!(headers["content-type"], "image/jpeg");
    assert_eq!(headers["content-length"], (3 * MB).to_string());
    let first = answer.body_mut().frame().await.expect("a piece");
    let mut read = first.expect("a piece").into_data().expect("bytes").to_vec();
    assert!(read.len() <= 64 * 1024, "{} at once", read.len());
    read.extend(whole(answer).await);
    assert!(read == picture, "it is another picture");
    inside.bench.end().await;
}

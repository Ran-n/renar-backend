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
use renar_api_shared::{Outside, Server, load_site_settings};
use renar_server::routes;
use tokio::time::timeout;

use crate::around::nobody;
use crate::upkeep::bench::Bench;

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

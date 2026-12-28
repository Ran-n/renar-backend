/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 20:01:07.096630
+ Revised: 	2026/12/28 13:19:17.526041
*/

//! The server asked without a port, so a test can let go of a request, or of an answer, at any
//! moment, and use up what the server's parts have room for.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use chrono::Utc;
use data_encoding::BASE64URL_NOPAD;
use http_body_util::BodyExt;
use renar_api_shared::{Outside, Server, load_site_settings};
use renar_fake_service::{Canned, FakeService};
use renar_model_auth::access_token;
use renar_server::routes;
use tokio::time::timeout;

use crate::around::{catalogues, nobody};
use crate::running::KEY;
use crate::upkeep::bench::Bench;

const MB: usize = 1024 * 1024;

pub struct Inside {
    pub bench: Bench,
    server: Server,
}

impl Inside {
    pub async fn new(outside: Outside, first: &str) -> Self {
        Self::given(outside, first, &[]).await
    }

    /// One with these settings too.
    pub async fn given(outside: Outside, first: &str, settings: &[(&str, &str)]) -> Self {
        let bench = Bench::given(outside, first, settings).await;
        let read = load_site_settings(&bench.app).await;
        read.expect("the settings");
        let server = Server::new(bench.app.clone(), routes());
        Self { bench, server }
    }

    pub async fn ask(&self, from: &str, request: Request) -> Response {
        let from: IpAddr = from.parse().expect("an address");
        self.server
            .answer(SocketAddr::new(from, 4711), request)
            .await
    }

    pub async fn get(&self, from: &str, path: &str) -> Response {
        self.ask(from, get(path)).await
    }

    /// Asks and hangs up as soon as the server has to wait for anything.
    async fn hang_up(&self, from: &str, path: &str) {
        let asked = timeout(Duration::ZERO, self.get(from, path)).await;
        assert!(asked.is_err(), "it was answered at once");
        self.bench.app.settled().await;
    }

    /// Uses up the room to decode pictures until what it gives is dropped.
    pub async fn occupied(&self) -> std::sync::mpsc::Sender<()> {
        let (free, freed) = std::sync::mpsc::channel::<()>();
        let (begin, started) = tokio::sync::oneshot::channel();
        let app = self.bench.app.clone();
        tokio::spawn(async move {
            let wait = move || {
                begin.send(()).expect("the test waits");
                freed.recv().expect_err("the test drops it");
            };
            app.decode(wait).await.expect("it ends");
        });
        started.await.expect("it begins");
        free
    }
}

fn get(path: &str) -> Request {
    Request::get(path).body(Body::empty()).expect("a request")
}

pub async fn whole(answer: Response) -> Vec<u8> {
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

/// Three pictures of the catalogues that take 6 GB, by what the database says of them.
const FULL: &str = "INSERT INTO images (id, hash, size_bytes, created_at)
    SELECT n, 'made-up-' || n, 2000000000, now() FROM generate_series(1, 3) n;
    INSERT INTO external_images (source, key, image_id)
    SELECT 'tmdb', 'made-up-' || n, n FROM generate_series(1, 3) n;";
const KEPT: &str = "SELECT count(*)::text FROM external_images";

#[tokio::test]
async fn a_picture_there_is_no_room_for_is_given_and_not_kept() {
    let picture = vec![9; 200 * 1024];
    let sent = picture.clone();
    let films = FakeService::start(move |_: &_| Canned::new(200, "image/jpeg", sent.clone()));
    let films = films.await.expect("a port");
    let path = BASE64URL_NOPAD.encode(b"/larkhollow.jpg");
    let path = format!("/images/artwork/{path}");
    for (first, kept, fetched) in [("", "1", 1), (FULL, "3", 2)] {
        let inside = Inside::new(catalogues((films.address(), films.address())), first).await;
        for _ in 0..2 {
            let answer = inside.get("203.0.113.9", &path).await;
            assert_eq!(answer.status(), 200);
            let headers = answer.headers();
            assert_eq!(headers["content-length"], picture.len().to_string());
            assert!(whole(answer).await == picture, "it is another picture");
        }
        inside.bench.has(KEPT, &[kept]).await;
        assert_eq!(films.received().len(), fetched);
        inside.bench.end().await;
    }
}

#[tokio::test]
async fn one_picture_is_decoded_at_a_time_and_waiting_holds_no_connection() {
    let inside = Inside::new(nobody(), "").await;
    let held = inside.occupied().await;
    let database = &inside.bench.app.database;
    let mut connections = Vec::new();
    // All but one.
    for _ in 0..14 {
        connections.push(database.begin().await.expect("a connection"));
    }
    let token = access_token(1, KEY, (Utc::now(), 5));
    let request = Request::patch("/auth/profile")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"avatar_b64": "bm8gcGljdHVyZQ=="}"#));
    let mut change = Box::pin(inside.ask("203.0.113.9", request.expect("a request")));
    let waits = timeout(Duration::from_secs(1), &mut change).await;
    assert!(waits.is_err(), "a second picture was looked at");
    connections.push(database.begin().await.expect("the last connection is free"));
    drop((connections, held));
    let answer = change.await;
    assert_eq!(answer.status(), 422);
    let told = br#"{"detail":"Could not read that image file"}"#;
    assert_eq!(whole(answer).await, told);
    inside.bench.end().await;
}

/// Asking for a name tells whether it is taken, like the sign-up's check: both draw on one budget.
#[tokio::test]
async fn names_tried_on_ones_own_account_are_counted_like_the_checks() {
    let strict = "UPDATE site_settings SET username_check_per_minute = 2";
    let inside = Inside::new(nobody(), strict).await;
    let rename = async |name: &str| {
        let token = access_token(1, KEY, (Utc::now(), 5));
        let request = Request::patch("/auth/profile")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"username": "{name}"}}"#)));
        let answer = inside.ask("203.0.113.9", request.expect("a request"));
        answer.await.status().as_u16()
    };
    let check = "/auth/username-available?username=nobody";
    assert_eq!(inside.get("203.0.113.9", check).await.status(), 200);
    assert_eq!(rename("bea").await, 409);
    assert_eq!(rename("cai").await, 429);
    assert_eq!(inside.get("203.0.113.9", check).await.status(), 429);
    assert_eq!(rename("Ana").await, 200, "one's own name tells nothing");
    inside.bench.end().await;
}

/// A flood from many addresses of one network is one flood, and what it earns meets the next address
/// of it. A ban stored by an older version, of a whole address, bars its network too.
#[tokio::test]
async fn a_network_of_the_new_kind_floods_and_is_banned_as_one() {
    let first = "UPDATE site_settings SET flood_ban_per_minute = 2;
        INSERT INTO banned_ips (ip, reason, created_at) VALUES ('2001:db8:9::1', 'old', now())";
    let inside = Inside::new(nobody(), first).await;
    assert_eq!(inside.get("2001:db8:9::7", "/").await.status(), 403);
    let mut statuses = Vec::new();
    for host in 1..5 {
        let from = format!("2001:db8::{host}");
        statuses.push(inside.get(&from, "/").await.status().as_u16());
    }
    assert_eq!(statuses, [200, 200, 429, 429]);
    assert_eq!(inside.get("2001:db8:0:1::1", "/").await.status(), 200);
    inside
        .bench
        .has("SELECT ip || ' ' || count FROM strikes", &["2001:db8:: 1"])
        .await;
    inside.bench.end().await;
}

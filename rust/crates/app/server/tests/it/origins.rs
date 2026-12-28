/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:57:56.806307
+ Revised: 	2026/12/28 04:43:55.497095
*/

//! What pages of other origins get: of the panel nothing, and of a change they may not ask for a
//! refusal like anybody's, counted and barred.

use axum::body::Body;
use axum::extract::Request;
use axum::http::Method;
use axum::response::Response;

use crate::around::nobody;
use crate::inside::{Inside, whole};

const FROM: &str = "203.0.113.9";
/// The web app's, which the settings list by themselves.
const WEB_APP: &str = "http://localhost:8550";
const ELSEWHERE: &str = "https://elsewhere.example.com";

fn asked((method, path): (Method, &str), origin: &str) -> Request {
    let request = Request::builder().method(method).uri(path);
    let request = request
        .header("host", "renar.test")
        .header("origin", origin)
        .header("access-control-request-method", "POST");
    request.body(Body::empty()).expect("a request")
}

fn shared_with(answer: &Response) -> Vec<&str> {
    let names = answer.headers().keys().map(axum::http::HeaderName::as_str);
    names
        .filter(|name| name.starts_with("access-control-"))
        .collect()
}

fn assert_protected(answer: &Response) {
    for name in [
        "content-security-policy",
        "referrer-policy",
        "strict-transport-security",
        "x-content-type-options",
        "x-frame-options",
    ] {
        assert!(answer.headers().contains_key(name), "{name}");
    }
}

#[tokio::test]
async fn no_page_of_another_origin_reads_the_panel() {
    let inside = Inside::new(nobody(), "").await;
    for path in ["/admin", "/admin/login", "/admin/users", "/admin/nowhere"] {
        for method in [Method::GET, Method::POST, Method::OPTIONS] {
            let call = format!("{method} {path}");
            let answer = inside.ask(FROM, asked((method, path), WEB_APP)).await;
            assert!(shared_with(&answer).is_empty(), "{call}");
            assert_eq!(answer.headers()["vary"], "Origin", "{call}");
        }
        let preflight = asked((Method::OPTIONS, path), WEB_APP);
        let status = inside.ask(FROM, preflight).await.status();
        assert!(!status.is_success(), "{path}: {status}");
    }
    // A path that only begins like it is the app's.
    for path in ["/health", "/administrators"] {
        let answer = inside.ask(FROM, asked((Method::GET, path), WEB_APP)).await;
        assert_eq!(answer.headers()["access-control-allow-origin"], WEB_APP);
    }
    let preflight = asked((Method::OPTIONS, "/lists"), WEB_APP);
    let answer = inside.ask(FROM, preflight).await;
    assert_eq!(answer.status(), 200);
    assert_protected(&answer);
    inside.bench.end().await;
}

#[tokio::test]
async fn a_change_asked_for_by_another_site_is_counted_and_barred() {
    let strict = "UPDATE site_settings SET rate_limit_per_minute = 2;
        INSERT INTO banned_ips (ip, reason, created_at) VALUES ('203.0.113.10', 'x', now())";
    let inside = Inside::new(nobody(), strict).await;
    let change = || asked((Method::POST, "/lists"), ELSEWHERE);
    let mut statuses = Vec::new();
    for _ in 0..3 {
        let answer = inside.ask(FROM, change()).await;
        assert_protected(&answer);
        statuses.push(answer.status().as_u16());
    }
    assert_eq!(statuses, [403, 403, 429]);
    let barred = inside.ask("203.0.113.10", change()).await;
    let page = inside.get("203.0.113.10", "/health").await;
    assert_eq!(barred.status(), 403);
    let (told, usual) = (whole(barred).await, whole(page).await);
    assert!(told == usual, "it is told of the origin");
    inside.bench.end().await;
}

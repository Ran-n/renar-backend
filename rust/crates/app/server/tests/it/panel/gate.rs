/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:05:47.205067
+ Revised: 	2026/12/25 18:14:36.178748
*/

//! Cloudflare Access before the panel, a panel that isn't at `/admin`, and offences at its door.

use std::sync::OnceLock;

use chrono::Utc;
use data_encoding::BASE64URL_NOPAD;
use renar_fake_service::{Canned, FakeService};
use renar_outside_access::Access;
use rsa::PrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use serde_json::json;
use sha2::Sha256;

use super::Browser;
use super::browser::{header, text};
use crate::around::nobody;
use crate::running::Running;

const TEAM: &str = "renar-test.example.com";
const GUARDED: [(&str, &str); 3] = [
    ("CF_ACCESS_TEAM_DOMAIN", TEAM),
    ("CF_ACCESS_AUD", "the panel"),
    ("ABUSE_GUARD_ENABLED", "true"),
];

fn key() -> &'static PrivateKey {
    static KEY: OnceLock<PrivateKey> = OnceLock::new();
    KEY.get_or_init(|| PrivateKey::new(&mut rand::rng(), 2048).expect("a key"))
}

fn part(value: &[u8]) -> String {
    BASE64URL_NOPAD.encode(value)
}

fn token(audience: &str) -> String {
    let claims = json!({
        "aud": [audience],
        "iss": format!("https://{TEAM}"),
        "exp": Utc::now().timestamp() + 300,
    });
    let header = json!({ "alg": "RS256", "kid": "one" });
    let text = [header, claims]
        .map(|value| part(value.to_string().as_bytes()))
        .join(".");
    let signature = SigningKey::<Sha256>::new(key().clone()).sign(text.as_bytes());
    format!(
        "Cf-Access-Jwt-Assertion: {text}.{}\r\n",
        part(&signature.to_bytes())
    )
}

#[tokio::test]
async fn only_what_came_through_access_sees_that_there_is_a_panel() {
    let keys = json!({ "keys": [{
        "kid": "one", "kty": "RSA", "use": "sig",
        "n": part(&key().n_bytes()), "e": part(&key().e_bytes()),
    }] });
    let service = FakeService::start(move |_| Canned::json(200, &keys));
    let service = service.await.expect("a port");
    let mut outside = nobody();
    outside.access = Access::at(service.address(), TEAM);
    let server = Running::with((outside, ""), &GUARDED).await;
    let browser = Browser::new(&server);
    // Many of them never ban: a tab left open mustn't shut the operator out.
    for _ in 0..12 {
        for call in [
            "GET /admin",
            "GET /admin/login",
            "POST /admin/login",
            "GET /admin/nothing",
        ] {
            let refused = browser.send(call, "", "").await;
            assert_eq!(
                (refused.status, text(&refused).as_str()),
                (404, r#"{"detail":"Not Found"}"#)
            );
        }
    }
    let wrong = browser
        .send("GET /admin/login", &token("another"), "")
        .await;
    assert_eq!(wrong.status, 404);
    let right = browser
        .send("GET /admin/login", &token("the panel"), "")
        .await;
    assert!(right.status == 200 && text(&right).contains("Sign in"));
    assert_eq!(browser.get("/health").await.status, 200);
    let offences = "SELECT ip FROM strikes UNION SELECT ip FROM banned_ips";
    assert!(server.schema.lines(offences).await.is_empty());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn without_the_keys_of_access_the_panel_is_shut() {
    let server = Running::with((nobody(), ""), &GUARDED).await;
    let browser = Browser::new(&server);
    let shut = browser
        .send("GET /admin/login", &token("the panel"), "")
        .await;
    assert_eq!(shut.status, 503);
    assert_eq!(
        text(&shut),
        r#"{"detail":"Admin access check unavailable"}"#
    );
    assert_eq!(browser.get("/admin/login").await.status, 404);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_moved_panel_is_only_where_it_was_moved() {
    let moved = [("ADMIN_PATH", "/a/panel"), ("ABUSE_GUARD_ENABLED", "false")];
    let server = Running::with((nobody(), ""), &moved).await;
    let browser = Browser::new(&server);
    let sent = browser.get("/a/panel/devices").await;
    let to = "/a/panel/login?next=%2Fa%2Fpanel%2Fdevices";
    assert_eq!((sent.status, header(&sent, "location")), (303, to));
    let page = text(&browser.get(to).await);
    assert!(page.contains(r#"action="/a/panel/login""#) && !page.contains("/admin"));
    let form = "username=seed_role&password=correct+horse+1&next=/admin/users";
    let first = browser.post("/a/panel/login", form).await;
    assert_eq!(header(&first, "location"), "/a/panel/enrol");
    assert!(header(&first, "set-cookie").contains("; Path=/a/panel;"));
    assert_eq!(browser.get("/admin/login").await.status, 404);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_wrong_sign_in_shuts_the_door_for_a_while() {
    let server = Running::with((nobody(), ""), &[("EXEMPT_IPS", r#"["192.0.2.1"]"#)]).await;
    let browser = Browser::new(&server);
    let wrong = browser.post("/admin/login", "username=a&password=b").await;
    assert_eq!(wrong.status, 401);
    assert_eq!(browser.get("/health").await.status, 429);
    let kind = Running::with((nobody(), ""), &[]).await;
    let browser = Browser::new(&kind);
    let wrong = browser.post("/admin/login", "username=a&password=b").await;
    assert_eq!(wrong.status, 401);
    assert_eq!(browser.get("/health").await.status, 200);
    assert!(kind.schema.lines("SELECT 1 FROM strikes").await.is_empty());
    server.stop().await.remove().await;
    kind.stop().await.remove().await;
}

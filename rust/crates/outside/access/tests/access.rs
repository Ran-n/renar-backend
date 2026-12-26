/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:53:49.945132
+ Revised: 	2026/12/26 00:42:46.578049
*/

//! Access as a stand-in for it answers, with keys made for the test.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use chrono::{DateTime, Utc};
use data_encoding::BASE64URL_NOPAD;
use renar_fake_service::{Canned, FakeService};
use renar_outside_access::{Access, Denied};
use rsa::PrivateKey;
use rsa::pkcs1v15::SigningKey;

use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use serde_json::{Value, json};
use sha2::Sha256;

const TEAM: &str = "renar-test.example.com";
const APPLICATION: &str = "the panel";
const NOW: i64 = 1_790_000_000;

fn made() -> PrivateKey {
    PrivateKey::new(&mut rand::rng(), 2048).expect("a key")
}

/// The key Access signs with. Making one takes long, so the tests share it.
fn its_key() -> &'static PrivateKey {
    static KEY: OnceLock<PrivateKey> = OnceLock::new();
    KEY.get_or_init(made)
}

fn others_key() -> &'static PrivateKey {
    static KEY: OnceLock<PrivateKey> = OnceLock::new();
    KEY.get_or_init(made)
}

fn part(value: &[u8]) -> String {
    BASE64URL_NOPAD.encode(value)
}

fn signed(key: &PrivateKey, header: &Value, claims: &Value) -> String {
    let text = |value: &Value| part(value.to_string().as_bytes());
    let text = format!("{}.{}", text(header), text(claims));
    let signature = SigningKey::<Sha256>::new(key.clone()).sign(text.as_bytes());
    format!("{text}.{}", part(&signature.to_bytes()))
}

fn header() -> Value {
    json!({ "alg": "RS256", "kid": "first", "typ": "JWT" })
}

/// Good claims but for what is given here; `null` leaves one out.
fn claims(other: &Value) -> Value {
    let mut claims = json!({
        "aud": [APPLICATION],
        "iss": format!("https://{TEAM}"),
        "iat": NOW,
        "exp": NOW + 300,
        "email": "operator@example.com",
    });
    let own = claims.as_object_mut().expect("an object");
    for (name, value) in other.as_object().expect("an object") {
        if value.is_null() {
            own.remove(name);
        } else {
            own.insert(name.clone(), value.clone());
        }
    }
    claims
}

fn token(other: &Value) -> String {
    signed(its_key(), &header(), &claims(other))
}

fn keys(name: &str) -> Value {
    let key = its_key();
    let (n, e) = (part(&key.n_bytes()), part(&key.e_bytes()));
    json!({ "keys": [
        { "kid": name, "kty": "EC", "crv": "P-256", "x": "AA", "y": "AA" },
        { "kid": name, "kty": "RSA", "alg": "RS256", "use": "sig", "n": n, "e": e },
    ] })
}

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(NOW, 0).expect("a moment")
}

async fn answering(status: u16, body: Value) -> (FakeService, Access) {
    let service = FakeService::start(move |_| Canned::json(status, &body));
    let service = service.await.expect("a port");
    let access = Access::at(service.address(), TEAM);
    (service, access)
}

async fn check(access: &Access, token: &str) -> Result<(), Denied> {
    access.check(token, APPLICATION, now()).await
}

#[tokio::test]
async fn what_access_signed_for_the_panel_is_let_through() {
    let (service, access) = answering(200, keys("first")).await;
    let good = [
        json!({}),
        json!({ "aud": APPLICATION }),
        json!({ "aud": ["another", APPLICATION] }),
        json!({ "exp": NOW - 30 }),
        json!({ "iat": NOW + 30, "nbf": NOW + 30 }),
    ];
    for other in good {
        assert_eq!(check(&access, &token(&other)).await, Ok(()), "{other}");
    }
    assert_eq!(service.received().len(), 1, "the keys are kept");
}

#[tokio::test]
async fn everything_else_is_refused_and_says_why_only_to_the_log() {
    let (_service, access) = answering(200, keys("first")).await;
    let wrong = [
        (json!({ "aud": ["another"] }), "wrong aud"),
        (json!({ "iss": "https://evil.example.com" }), "wrong iss"),
        (json!({ "exp": NOW - 3600 }), "expired"),
        (json!({ "exp": null }), "missing claim"),
        (json!({ "aud": null }), "missing claim"),
        (json!({ "iss": null }), "missing claim"),
        (json!({ "nbf": NOW + 3600 }), "invalid token"),
        (json!({ "iat": NOW + 3600 }), "invalid token"),
        (json!({ "exp": "soon" }), "invalid token"),
    ];
    for (other, reason) in wrong {
        let refused = Err(Denied::Refused(reason));
        assert_eq!(check(&access, &token(&other)).await, refused, "{other}");
    }
    let forged = signed(others_key(), &header(), &claims(&json!({})));
    let bad_signature = Err(Denied::Refused("bad signature"));
    assert_eq!(check(&access, &forged).await, bad_signature);
}

#[tokio::test]
async fn a_token_cant_choose_how_it_is_checked() {
    let (_service, access) = answering(200, keys("first")).await;
    let claims = claims(&json!({}));
    for (name, reason) in [("HS256", "invalid token"), ("none", "invalid token")] {
        let header = json!({ "alg": name, "kid": "first" });
        let token = signed(its_key(), &header, &claims);
        assert_eq!(check(&access, &token).await, Err(Denied::Refused(reason)));
    }
    let (signed, _) = token(&json!({})).rsplit_once('.').map_or_else(
        || (String::new(), String::new()),
        |(signed, signature)| (signed.to_owned(), signature.to_owned()),
    );
    let bare = check(&access, &format!("{signed}.")).await;
    assert_eq!(bare, Err(Denied::Refused("bad signature")));
}

#[tokio::test]
async fn what_is_no_token_never_has_the_keys_fetched() {
    let (service, access) = answering(200, keys("first")).await;
    let refused = |reason| Err(Denied::Refused(reason));
    assert_eq!(check(&access, "").await, refused("missing"));
    for token in ["not.a.jwt", "a", "..", "é.é.é"] {
        assert_eq!(check(&access, token).await, refused("malformed"), "{token}");
    }
    assert!(service.received().is_empty());
}

#[tokio::test]
async fn without_the_keys_nobody_is_let_through() {
    let token = token(&json!({}));
    let nowhere = Access::at("http://127.0.0.1:9/", TEAM);
    let unavailable = |checked| matches!(checked, Err(Denied::Unavailable(_)));
    assert!(unavailable(check(&nowhere, &token).await));
    let (_service, access) = answering(500, keys("first")).await;
    assert!(unavailable(check(&access, &token).await));
    let (_service, access) = answering(200, json!({ "keys": [] })).await;
    assert!(matches!(
        check(&access, &token).await,
        Err(Denied::Broken(_))
    ));
}

/// Lets this much time go by.
async fn wait(seconds: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(seconds)).await;
    tokio::time::resume();
}

#[tokio::test]
async fn keys_that_cant_be_fetched_are_asked_for_once_in_a_while_not_by_every_request() {
    let (service, access) = answering(500, keys("first")).await;
    let token = token(&json!({}));
    for _ in 0..3 {
        let checked = check(&access, &token).await;
        assert!(matches!(checked, Err(Denied::Unavailable(_))));
    }
    assert_eq!(service.received().len(), 1, "the failure is remembered");
    wait(11).await;
    assert!(check(&access, &token).await.is_err());
    assert_eq!(service.received().len(), 1, "but not for ever");
}

/// Anyone can send a token with a key nobody knows. While the keys can't be fetched again, that
/// holds up nobody whose key is known.
#[tokio::test]
async fn a_failure_to_renew_the_keys_leaves_those_that_are_known() {
    static ASKED: AtomicU32 = AtomicU32::new(0);
    let service = FakeService::start(|_| {
        if ASKED.fetch_add(1, Ordering::Relaxed) == 0 {
            Canned::json(200, &keys("first"))
        } else {
            Canned::json(500, &json!({}))
        }
    });
    let service = service.await.expect("a port");
    let access = Access::at(service.address(), TEAM);
    let good = token(&json!({}));
    assert_eq!(check(&access, &good).await, Ok(()));
    wait(31).await;
    let other = json!({ "alg": "RS256", "kid": "other", "typ": "JWT" });
    let unknown = signed(its_key(), &other, &claims(&json!({})));
    assert_eq!(service.received().len(), 1);
    for _ in 0..3 {
        let checked = check(&access, &unknown).await;
        assert!(matches!(checked, Err(Denied::Unavailable(_))));
        assert_eq!(check(&access, &good).await, Ok(()));
    }
    assert_eq!(service.received().len(), 1, "asked once for all three");
}

#[tokio::test]
async fn new_keys_are_fetched_for_a_name_nobody_knows_but_not_for_everyone_who_sends_one() {
    let (service, access) = answering(200, keys("second")).await;
    let unknown = token(&json!({}));
    let refused = Err(Denied::Refused("bad signature"));
    for _ in 0..3 {
        assert_eq!(check(&access, &unknown).await, refused);
    }
    assert_eq!(service.received().len(), 1, "asked once for all three");
    wait(31).await;
    assert_eq!(check(&access, &unknown).await, refused);
    assert_eq!(service.received().len(), 1, "and once more since");
}

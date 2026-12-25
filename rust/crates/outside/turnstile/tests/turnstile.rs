/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.014715
+ Revised: 	2026/12/25 15:41:05.554326
*/

//! When someone counts as a person, against a stand-in of this PC.

use renar_fake_service::{Canned, FakeService};
use renar_outside_turnstile::Turnstile;
use renar_platform_settings::Secret;
use serde_json::{Value, json};

fn key() -> Secret {
    Secret::new("a made-up key".to_owned())
}

async fn accepted(status: u16, answer: Value) -> bool {
    let service = FakeService::start(move |_| Canned::json(status, &answer))
        .await
        .expect("a port");
    let turnstile = Turnstile::at(service.address());
    turnstile.accepts("a token", "203.0.113.5", &key()).await
}

#[tokio::test]
async fn only_a_plain_yes_is_a_yes() {
    assert!(accepted(200, json!({ "success": true })).await);
    assert!(!accepted(200, json!({ "success": false, "error-codes": ["x"] })).await);
    assert!(!accepted(200, json!({ "success": "yes" })).await);
    assert!(!accepted(200, json!({})).await);
    assert!(!accepted(200, json!([true])).await);
    assert!(!accepted(500, json!({ "success": true })).await);
}

#[tokio::test]
async fn it_is_told_the_key_the_token_and_the_address() {
    let service = FakeService::start(|_| Canned::json(200, &json!({ "success": true })))
        .await
        .expect("a port");
    let turnstile = Turnstile::at(service.address());
    assert!(turnstile.accepts("a+token", "203.0.113.5", &key()).await);
    assert!(turnstile.accepts("a+token", "", &key()).await);
    assert!(!turnstile.accepts("", "203.0.113.5", &key()).await);
    let bodies: Vec<_> = service
        .received()
        .into_iter()
        .map(|received| received.body)
        .collect();
    let expected: [&[u8]; 2] = [
        b"secret=a+made-up+key&response=a%2Btoken&remoteip=203.0.113.5",
        b"secret=a+made-up+key&response=a%2Btoken",
    ];
    assert_eq!(bodies, expected);
}

#[tokio::test]
async fn a_service_that_cant_be_asked_accepts_nobody() {
    let nowhere = Turnstile::at("http://127.0.0.1:9/");
    assert!(!nowhere.accepts("a token", "", &key()).await);
}

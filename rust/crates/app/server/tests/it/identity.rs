/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.276362
+ Revised: 	2026/12/29 09:20:36.569656
*/

//! Which names and addresses are one person's, however they are typed, and what asking for somebody
//! else's costs.

use chrono::Utc;
use renar_model_auth::access_token;
use serde_json::{Value, json};

use crate::around::nobody;
use crate::running::{Answer, KEY, Running};

const PASSWORD: &str = "correct horse 1";
/// An address as the sign-up keeps it.
const ADDRESS: &str = "xos\u{e9}@b\u{fc}cher.example";

/// A server where anyone signs up without the test for people.
async fn open() -> Running {
    Running::with((nobody(), ""), &[("TURNSTILE_ENABLED", "false")]).await
}

async fn sign_up(server: &Running, name: &str, email: &str) -> Answer {
    let form =
        json!({"username": name, "email": email, "password": PASSWORD, "accepts_terms": true});
    server
        .ask("POST /auth/register", "", &form.to_string())
        .await
}

/// The status of a sign-in by a name or an address, as a form writes it.
async fn sign_in(server: &Running, name: &str) -> u16 {
    let bytes = name.bytes().map(|byte| format!("%{byte:02X}"));
    let form = format!(
        "username={}&password=correct+horse+1",
        bytes.collect::<String>()
    );
    let length = form.len();
    let request = format!(
        "POST /auth/login HTTP/1.1\r\nHost: renar.test\r\nConnection: close\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {length}\r\n\r\n{form}"
    );
    server.send(request.as_bytes()).await.status
}

fn told(answer: &Answer) -> (u16, Value) {
    let body: Value = serde_json::from_slice(&answer.body).expect("JSON");
    (answer.status, body["detail"].clone())
}

/// Each spelling is one that the sign-up takes for the same address.
#[tokio::test]
async fn whoever_signed_up_signs_in_with_any_spelling_of_their_address() {
    let server = open().await;
    let spelt = "Xose\u{301}@B\u{fc}cher.example";
    let made = sign_up(&server, "Mara Vale", spelt).await;
    assert_eq!(made.status, 201, "{:?}", told(&made));
    let stored = "SELECT email FROM users WHERE username = 'Mara Vale'";
    assert_eq!(server.schema.lines(stored).await, [ADDRESS]);
    let confirmed = "UPDATE users SET email_confirmed = true WHERE username = 'Mara Vale'";
    server.schema.run(confirmed).await;
    for name in [
        ADDRESS,
        spelt,
        " XOS\u{c9}@xn--bcher-kva.example ",
        "mara vale",
        "MaraVale",
        "nobody@xn--bcher-kva.example",
    ] {
        let expected = if name.starts_with("nobody") { 401 } else { 200 };
        assert_eq!(sign_in(&server, name).await, expected, "{name}");
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_name_or_an_address_that_only_looks_new_is_taken() {
    let server = open().await;
    let made = sign_up(&server, "Mara Vale", ADDRESS).await;
    assert_eq!(made.status, 201);
    let taken = (409, json!("Username or email already taken"));
    for (name, email) in [
        ("MaraVale", "new@example.org"),
        ("m ara\u{2003}vale", "new@example.org"),
        ("other", "seed_pl\u{430}in@example.com"),
        ("other", "x\u{43e}s\u{e9}@b\u{fc}cher.example"),
    ] {
        let refused = sign_up(&server, name, email).await;
        assert_eq!(told(&refused), taken, "{name} {email}");
    }
    // Letters without an accent are never taken for one another.
    let made = sign_up(&server, "other", "seed_p1ain@example.com").await;
    assert_eq!(made.status, 201, "{:?}", told(&made));
    server.stop().await.remove().await;
}

/// The answer tells who has an account, so it costs what a code would, and soon there is none.
#[tokio::test]
async fn only_so_many_addresses_can_be_tried() {
    let server = Running::beside(nobody(), "").await;
    let token = |user| access_token(user, KEY, (Utc::now(), 5));
    let (known, fresh) = (token(1), token(5));
    for (call, token) in [
        ("PATCH /auth/profile", &known),
        ("POST /auth/change-unconfirmed-email-session", &fresh),
    ] {
        let mut statuses = Vec::new();
        for name in ["seed_full", "seed_long", "seed_code", "seed_role"] {
            let form =
                json!({ "email": format!("{name}@example.com"), "current_password": PASSWORD })
                    .to_string();
            statuses.push(server.ask(call, token, &form).await.status);
        }
        assert_eq!(statuses, [409, 409, 409, 429], "{call}");
    }
    server.stop().await.remove().await;
}

/// Another spelling of one's own address isn't somebody else's.
#[tokio::test]
async fn ones_own_address_in_other_letters_is_free() {
    let server = Running::beside(nobody(), "").await;
    let token = access_token(5, KEY, (Utc::now(), 5));
    let call = "POST /auth/change-unconfirmed-email-session";
    let form = json!({ "email": "seed_fr\u{435}sh@example.com", "current_password": PASSWORD })
        .to_string();
    let changed = server.ask(call, &token, &form).await;
    assert_eq!(changed.status, 200, "{:?}", told(&changed));
    let stored = "SELECT email || ' ' || email_key FROM users WHERE id = 5";
    let both = "seed_fr\u{435}sh@example.com seed_fresh@example.com";
    assert_eq!(server.schema.lines(stored).await, [both]);
    server.stop().await.remove().await;
}

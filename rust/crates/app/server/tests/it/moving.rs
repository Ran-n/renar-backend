/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 09:20:36.389294
+ Revised: 	2026/12/29 10:16:50.931954
*/

//! Moving an account to another address: who may ask, and who is told.

use std::sync::Arc;

use chrono::Utc;
use renar_api_shared::Outside;
use renar_model_auth::access_token;
use serde_json::{Value, json};

use crate::accounts::Letters;
use crate::around::nobody;
use crate::panel::browser::fresh_code;
use crate::running::{Answer, KEY, Running};

const PASSWORD: &str = "correct horse 1";
const PROFILE: &str = "PATCH /auth/profile";
const MEND: &str = "POST /auth/change-unconfirmed-email-session";
const CONFIRM: &str = "POST /auth/confirm-email-session";
const NEW: &str = "new@example.org";
const OLD: &str = "seed_plain@example.com";
const PLAIN: i32 = 1;
const FRESH: i32 = 5;
/// The account of the seed with an authenticator.
const GUARDED: i32 = 9;
const WRONG: &str = "Current password is incorrect";
const NEEDED: &str = "Changing the email needs your password: update the app";

async fn server(letters: &Letters, first: &str) -> Running {
    let outside = Outside {
        mailer: Arc::new(letters.clone()),
        ..nobody()
    };
    Running::beside(outside, first).await
}

/// Asks as this account, and gives the status and why it was refused.
async fn ask(server: &Running, (call, user): (&str, i32), body: Value) -> (u16, Value) {
    let token = access_token(user, KEY, (Utc::now(), 5));
    let answer: Answer = server.ask(call, &token, &body.to_string()).await;
    let told: Value = serde_json::from_slice(&answer.body).expect("JSON");
    (answer.status, told["detail"].clone())
}

async fn addresses(server: &Running, user: i32) -> Vec<String> {
    let both =
        format!("SELECT email || ' ' || coalesce(pending_email, '') FROM users WHERE id = {user}");
    server.schema.lines(&both).await
}

/// 400 and not 401, which the app takes for the end of the session.
#[tokio::test]
async fn no_address_changes_without_the_password() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    for (call, user) in [(PROFILE, PLAIN), (MEND, FRESH)] {
        let before = addresses(&server, user).await;
        for (sent, told) in [
            (json!({ "email": NEW }), NEEDED),
            (json!({ "email": NEW, "current_password": "" }), NEEDED),
            (json!({ "email": NEW, "current_password": "wrong" }), WRONG),
        ] {
            let refused = ask(&server, (call, user), sent).await;
            assert_eq!(refused, (400, json!(told)), "{call}");
        }
        assert_eq!(addresses(&server, user).await, before);
    }
    assert!(letters.all().is_empty());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_authenticator_must_agree_to_another_address() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    let sent = |code: Option<&str>| json!({ "email": NEW, "current_password": PASSWORD, "code": code.unwrap_or_default() });
    let guarded = (PROFILE, GUARDED);
    let missing = ask(&server, guarded, sent(None)).await;
    assert_eq!(missing, (400, json!("code_required")));
    let wrong = ask(&server, guarded, sent(Some("12345"))).await;
    assert_eq!(wrong, (400, json!("Wrong authenticator code")));
    assert!(letters.all().is_empty());
    let right = ask(&server, guarded, sent(Some(&fresh_code(&server).await))).await;
    assert_eq!(right, (200, Value::Null));
    assert_eq!(letters.last().0, NEW);
    server.stop().await.remove().await;
}

/// The one code goes to the new address. The old one, which may no longer be read, is told at the end.
#[tokio::test]
async fn the_new_address_gets_the_code_and_the_old_one_the_news() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    let to = json!({ "email": NEW, "current_password": PASSWORD });
    assert_eq!(ask(&server, (PROFILE, PLAIN), to).await.0, 200);
    let (address, code) = letters.last();
    assert_eq!((address.as_str(), letters.all().len()), (NEW, 1));
    assert_eq!(addresses(&server, PLAIN).await, [format!("{OLD} {NEW}")]);
    let confirmed = ask(&server, (CONFIRM, PLAIN), json!({ "code": code })).await;
    assert_eq!(confirmed.0, 200);
    assert_eq!(addresses(&server, PLAIN).await, [format!("{NEW} ")]);
    let all = letters.all();
    let news = all.last().expect("a letter");
    assert_eq!((news.to.as_str(), all.len()), (OLD, 2));
    for text in [&news.text, &news.html] {
        assert!(
            text.contains("seed_plain") && text.contains("was changed"),
            "{text}"
        );
        assert!(!text.contains(NEW), "{text}");
    }
    server.stop().await.remove().await;
}

/// An address that nobody proved may be a stranger's.
#[tokio::test]
async fn an_old_address_that_was_waved_through_is_told_nothing() {
    let letters = Letters::default();
    let waved = "UPDATE users SET email_confirmation_bypassed = true WHERE id = 1";
    let server = server(&letters, waved).await;
    let to = json!({ "email": NEW, "current_password": PASSWORD });
    assert_eq!(ask(&server, (PROFILE, PLAIN), to).await.0, 200);
    let code = json!({ "code": letters.last().1 });
    assert_eq!(ask(&server, (CONFIRM, PLAIN), code).await.0, 200);
    assert_eq!(letters.all().len(), 1);
    server.stop().await.remove().await;
}

/// The app sends the present address with every change, and alone to call a move off.
#[tokio::test]
async fn staying_where_one_is_needs_no_password() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    let to = json!({ "email": NEW, "current_password": PASSWORD });
    assert_eq!(ask(&server, (PROFILE, PLAIN), to).await.0, 200);
    let with_more = json!({ "email": OLD, "language": "gl" });
    assert_eq!(ask(&server, (PROFILE, PLAIN), with_more).await.0, 200);
    assert_eq!(addresses(&server, PLAIN).await, [format!("{OLD} {NEW}")]);
    let alone = json!({ "email": OLD });
    assert_eq!(ask(&server, (PROFILE, PLAIN), alone).await.0, 200);
    assert_eq!(addresses(&server, PLAIN).await, [format!("{OLD} ")]);
    server.stop().await.remove().await;
}

/// Another address stands in for one that was never confirmed, from the profile too: nothing waits, so whoever
/// is refused at the sign-in later has one address to look at.
#[tokio::test]
async fn an_address_nobody_confirmed_is_replaced_at_once() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    let to = json!({ "email": NEW, "current_password": PASSWORD });
    assert_eq!(ask(&server, (PROFILE, FRESH), to).await.0, 200);
    assert_eq!(addresses(&server, FRESH).await, [format!("{NEW} ")]);
    let (address, code) = letters.last();
    assert_eq!(address, NEW);
    let confirmed = ask(&server, (CONFIRM, FRESH), json!({ "code": code })).await;
    assert_eq!(confirmed.0, 200);
    assert_eq!(letters.all().len(), 1, "the address before was nobody's");
    server.stop().await.remove().await;
}

/// A session gives no endless guesses at the password. Leaving it out is no guess.
#[tokio::test]
async fn wrong_passwords_run_out() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    for _ in 0..12 {
        let missing = ask(&server, (PROFILE, PLAIN), json!({ "email": NEW })).await;
        assert_eq!(missing.0, 400);
    }
    let wrong = json!({ "email": NEW, "current_password": "wrong" });
    let mut statuses = Vec::new();
    while statuses.last() != Some(&429) && statuses.len() < 50 {
        statuses.push(ask(&server, (PROFILE, PLAIN), wrong.clone()).await.0);
    }
    assert_eq!((statuses[0], statuses.last()), (400, Some(&429)));
    let right = json!({ "email": NEW, "current_password": PASSWORD });
    assert_eq!(ask(&server, (PROFILE, PLAIN), right).await.0, 429);
    assert!(letters.all().is_empty());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_authenticator_must_agree_to_mending_an_address_too() {
    let letters = Letters::default();
    let unproven = "UPDATE users SET email_confirmed = false, created_at = now() WHERE id = 9";
    let server = server(&letters, unproven).await;
    let mut form = json!({ "email": NEW, "current_password": PASSWORD });
    let missing = ask(&server, (MEND, GUARDED), form.clone()).await;
    assert_eq!(missing, (400, json!("code_required")));
    form["code"] = fresh_code(&server).await.into();
    assert_eq!(ask(&server, (MEND, GUARDED), form).await.0, 200);
    assert_eq!(letters.last().0, NEW);
    server.stop().await.remove().await;
}

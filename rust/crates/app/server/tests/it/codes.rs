/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:57:57.335436
+ Revised: 	2026/12/29 09:20:36.599294
*/

//! How many codes are mailed in a day: of an account, to an address, and of the whole site.

use std::sync::Arc;

use chrono::Utc;
use renar_api_shared::Outside;
use renar_model_auth::{access_token, email_hash};
use serde_json::{Value, json};

use crate::accounts::Letters;
use crate::around::nobody;
use crate::panel::heard::Heard;
use crate::running::{Answer, KEY, Running};

/// Anybody signs up, without a check that they are a person.
const OPEN: &str = "INSERT INTO site_settings (id, invite_only, turnstile_enabled,
        auth_rate_limit_per_minute, register_per_hour_per_ip, rate_limit_per_minute,
        flood_ban_per_minute, login_backoff_threshold, login_backoff_account_threshold,
        login_backoff_minutes, probe_ban_threshold, probe_window_minutes, ban_minutes,
        strike_ban_threshold)
    VALUES (1, false, false, 100, 100, 600, 6000, 5, 50, 15, 20, 10, 60, 3);";
const TOLD: &str = "Too many resend requests. Please wait before trying again.";
const ACCOUNTS: &str = "SELECT count(*)::text FROM users WHERE id > 100";
const RESEND: &str = "POST /auth/resend-confirmation-session";
const PASSWORD: &str = "correct horse 1";
/// The account of the seed without a confirmed address.
const FRESH: i32 = 5;

/// Codes mailed an hour ago, by a server that was started again since: how many, of whom, to whom.
fn mailed(count: i32, (user_id, to): (i32, &str)) -> String {
    let hash = data_encoding::HEXLOWER.encode(&email_hash(to));
    format!(
        "INSERT INTO email_confirmation_codes
            (user_id, code_hash, purpose, attempts, created_at, expires_at, consumed_at, address_hash)
        SELECT {user_id}, 'x', 'register', 0, now() - interval '1 hour', now(), now(), '\\x{hash}'
        FROM generate_series(1, {count});"
    )
}

async fn server(letters: &Letters, first: &str) -> Running {
    let outside = Outside {
        mailer: Arc::new(letters.clone()),
        ..nobody()
    };
    Running::beside(outside, &format!("{OPEN}{first}")).await
}

async fn sign_up(server: &Running, email: &str) -> Answer {
    let form = json!({
        "username": "Saltwren",
        "email": email,
        "password": PASSWORD,
        "accepts_terms": true,
    });
    server
        .ask("POST /auth/register", "", &form.to_string())
        .await
}

fn wait_s(answer: &Answer) -> i64 {
    let told: Value = serde_json::from_slice(&answer.body).expect("JSON");
    assert_eq!((answer.status, &told["detail"]), (429, &json!(TOLD)));
    let mut headers = answer.headers.iter();
    let wait = headers.find(|(name, _)| name == "retry-after");
    wait.expect("a wait").1.parse().expect("seconds")
}

#[tokio::test]
async fn an_address_gets_eight_codes_a_day_whoever_asks() {
    let letters = Letters::default();
    let to = "target@example.org";
    let sent = mailed(5, (1, to)) + &mailed(3, (2, to));
    let server = server(&letters, &sent).await;
    let hour = 60 * 60;
    let wait = wait_s(&sign_up(&server, "Target@Example.org").await);
    assert!((22 * hour..=23 * hour + 1).contains(&wait), "{wait}");
    assert_eq!(server.schema.lines(ACCOUNTS).await, ["0"], "none was made");
    let other = sign_up(&server, "another@example.org").await;
    assert_eq!(other.status, 201);
    let kept = "SELECT encode(address_hash, 'hex') FROM email_confirmation_codes
        ORDER BY id DESC LIMIT 1";
    let hash = data_encoding::HEXLOWER.encode(&email_hash("another@example.org"));
    assert_eq!(server.schema.lines(kept).await, [hash]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_account_has_ten_codes_mailed_a_day() {
    let letters = Letters::default();
    let server = server(&letters, &mailed(10, (FRESH, "before@example.org"))).await;
    let token = access_token(FRESH, KEY, (Utc::now(), 5));
    wait_s(&server.ask(RESEND, &token, "").await);
    let older = "UPDATE email_confirmation_codes SET created_at = now() - interval '25 hours'
        WHERE id = (SELECT min(id) FROM email_confirmation_codes)";
    server.schema.run(older).await;
    assert_eq!(server.ask(RESEND, &token, "").await.status, 204);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn very_many_codes_of_the_whole_site_are_told_to_the_log_once() {
    let letters = Letters::default();
    let server = server(&letters, &mailed(200, (1, "before@example.org"))).await;
    let (heard, _guard) = Heard::listen();
    let token = access_token(FRESH, KEY, (Utc::now(), 5));
    for _ in 0..2 {
        assert_eq!(server.ask(RESEND, &token, "").await.status, 204);
    }
    assert_eq!(heard.with("over 200 confirmation codes").len(), 1);
    heard.keeps(&["seed_fresh@example.com"]);
    server.stop().await.remove().await;
}

const TARGET: &str = "target@example.org";
const PENDING: &str = "SELECT coalesce(pending_email, '') FROM users WHERE id = 3";

/// Two accounts had codes for a move to somebody's address mailed there.
fn moves() -> String {
    let sent = mailed(1, (1, TARGET)) + &mailed(2, (2, TARGET));
    sent.replace("'register'", "'change_confirm'")
}

/// A third one is about to do the same.
const MOVING: &str = "UPDATE users SET pending_email = 'target@example.org' WHERE id = 3;
    INSERT INTO email_confirmation_codes
        (user_id, code_hash, purpose, attempts, created_at, expires_at)
    VALUES (3, 'x', 'change_confirm', 0, now() - interval '1 hour', now());";

/// Whoever wants to move to an address may not own it, so they leave what its owner needs. Once the owner
/// has the address there is nothing left to move to.
#[tokio::test]
async fn strangers_who_move_to_an_address_leave_room_for_its_owner() {
    let letters = Letters::default();
    let server = server(&letters, &format!("{}{MOVING}", moves())).await;
    let token = access_token(3, KEY, (Utc::now(), 5));
    wait_s(&server.ask(RESEND, &token, "").await);
    assert_eq!(server.schema.lines(PENDING).await, [TARGET]);
    assert_eq!(sign_up(&server, TARGET).await.status, 201);
    assert_eq!(letters.last().0, TARGET);
    let answer = server.ask(RESEND, &token, "").await;
    assert_eq!(answer.status, 409);
    let told: Value = serde_json::from_slice(&answer.body).expect("JSON");
    assert_eq!(told, json!({ "detail": "Email already taken" }));
    assert_eq!(server.schema.lines(PENDING).await, [""]);
    let good = "SELECT count(*)::text FROM email_confirmation_codes
        WHERE user_id = 3 AND consumed_at IS NULL";
    assert_eq!(server.schema.lines(good).await, ["0"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn one_account_gets_three_codes_to_an_address_it_hasnt_proven() {
    let letters = Letters::default();
    let (fresh, plain) = ("seed_fresh@example.com", "seed_plain@example.com");
    let sent = mailed(3, (FRESH, fresh)) + &mailed(7, (1, plain));
    let server = server(&letters, &sent).await;
    let token = access_token(FRESH, KEY, (Utc::now(), 5));
    wait_s(&server.ask(RESEND, &token, "").await);
    // An address it moves to instead has its own three.
    for (user, status) in [(FRESH, 200), (1, 200)] {
        let token = access_token(user, KEY, (Utc::now(), 5));
        let to = json!({ "email": format!("new{user}@example.org"), "current_password": PASSWORD })
            .to_string();
        let answer = server.ask("PATCH /auth/profile", &token, &to);
        assert_eq!(answer.await.status, status, "{user}");
        assert_eq!(letters.last().0, format!("new{user}@example.org"));
    }
    server.stop().await.remove().await;
}

/// Somebody else gets the address while its code is on the way.
#[tokio::test]
async fn a_move_to_an_address_that_was_taken_meanwhile_is_called_off() {
    let letters = Letters::default();
    let server = server(&letters, "").await;
    let token = access_token(3, KEY, (Utc::now(), 5));
    let to = json!({ "email": TARGET, "current_password": PASSWORD }).to_string();
    let begun = server.ask("PATCH /auth/profile", &token, &to).await;
    assert_eq!(begun.status, 200);
    let (address, code) = letters.last();
    assert_eq!(address, TARGET);
    let take = "UPDATE users SET email = 'target@example.org', email_key = 'target@example.org'
        WHERE id = 2";
    server.schema.run(take).await;
    let code = json!({ "code": code }).to_string();
    let confirm = "POST /auth/confirm-email-session";
    assert_eq!(server.ask(confirm, &token, &code).await.status, 409);
    assert_eq!(letters.all().len(), 1, "a letter went out");
    assert_eq!(server.schema.lines(PENDING).await, [""]);
    server.stop().await.remove().await;
}

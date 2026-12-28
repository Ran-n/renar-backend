/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:57:57.335436
+ Revised: 	2026/12/28 04:43:55.303474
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
        "password": "correct horse 1",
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
async fn an_address_gets_five_codes_a_day_whoever_asks() {
    let letters = Letters::default();
    let to = "target@example.org";
    let sent = mailed(3, (1, to)) + &mailed(2, (2, to));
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

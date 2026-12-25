/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.955239
+ Revised: 	2026/12/25 21:08:14.415849
*/

//! What signing up leaves in the database, where no answer shows it.

use std::sync::{Arc, Mutex};

use chrono::Utc;
use renar_api_shared::Outside;
use renar_model_auth::access_token;
use renar_outside_mail::{Letter, MailStatus, Mailer, Sending};
use serde_json::{Value, json};

use crate::around::nobody;
use crate::running::{Answer, KEY, Running};

const INVITED: &str = "INSERT INTO invite_codes (code, max_uses, uses, revoked, created_at)
    VALUES ('made-up-invite', 2, 0, false, now());
    INSERT INTO site_settings (id, invite_only, turnstile_enabled, auth_rate_limit_per_minute, register_per_hour_per_ip,
        rate_limit_per_minute, flood_ban_per_minute, login_backoff_threshold,
        login_backoff_account_threshold, login_backoff_minutes, probe_ban_threshold,
        probe_window_minutes, ban_minutes, strike_ban_threshold)
    VALUES (1, true, false, 100, 100, 600, 6000, 5, 50, 15, 20, 10, 60, 3);";
const NAME: &str = "Saltwren";
const PASSWORD: &str = "correct horse 1";

/// Keeps the letters instead of sending them.
#[derive(Clone, Default)]
pub struct Letters(Arc<Mutex<Vec<Letter>>>);

impl Mailer for Letters {
    fn send(&self, letter: Letter) -> Sending<'_> {
        self.0.lock().expect("the letters").push(letter);
        Box::pin(std::future::ready(MailStatus::Sent))
    }
}

impl Letters {
    /// The last letter's address and code.
    pub fn last(&self) -> (String, String) {
        let letters = self.0.lock().expect("the letters");
        let letter = letters.last().expect("a letter");
        let code = letter.text.split("code is: ").nth(1).expect("a code");
        (letter.to.clone(), code.chars().take(6).collect())
    }
}

async fn invite_only(letters: &Letters) -> Running {
    let outside = Outside {
        mailer: Arc::new(letters.clone()),
        ..nobody()
    };
    Running::beside(outside, INVITED).await
}

async fn sign_up(server: &Running, invite: &str) -> Answer {
    let form = json!({
        "username": format!(" {NAME} "),
        "email": "Saltwren@Example.ORG",
        "password": PASSWORD,
        "invite_code": format!("{invite}\n"),
        "accepts_terms": true,
    });
    server
        .ask("POST /auth/register", "", &form.to_string())
        .await
}

fn json(answer: &Answer) -> Value {
    serde_json::from_slice(&answer.body).expect("JSON")
}

const ACCOUNT: &str = "SELECT username || ' ' || username_key || ' ' || email || ' '
    || email_confirmed || ' ' || (terms_accepted_at > now() - interval '1 minute')
    FROM users WHERE id > 100";
const CODE: &str = "SELECT purpose || ' ' || attempts || ' ' || (consumed_at IS NOT NULL) || ' '
    || (code_hash LIKE '$2b$%') FROM email_confirmation_codes";
const INVITE: &str = "SELECT uses || ' ' || (last_used_at IS NOT NULL) FROM invite_codes";

#[tokio::test]
async fn a_sign_up_writes_down_the_terms_the_invite_and_the_code() {
    let letters = Letters::default();
    let server = invite_only(&letters).await;
    let schema = &server.schema;
    let refused = json(&sign_up(&server, "another").await);
    assert_eq!(refused, json!({ "detail": "Invalid invite code" }));
    assert_eq!(schema.lines(INVITE).await, ["0 false"]);
    let answer = sign_up(&server, "made-up-invite").await;
    assert_eq!(answer.status, 201, "{}", json(&answer));
    let (to, code) = letters.last();
    assert_eq!(to, "saltwren@example.org");
    let made = "Saltwren saltwren saltwren@example.org false true";
    assert_eq!(schema.lines(ACCOUNT).await, [made]);
    assert_eq!(schema.lines(INVITE).await, ["1 true"]);
    assert_eq!(schema.lines(CODE).await, ["register 0 false true"]);
    let form = json!({ "username": NAME, "password": PASSWORD, "code": code }).to_string();
    let answer = server.ask("POST /auth/confirm-email", "", &form).await;
    assert_eq!(json(&answer), json!({ "status": "confirmed" }));
    assert_eq!(schema.lines(CODE).await, ["register 0 true true"]);
    let confirmed = "SELECT email_confirmed::text FROM users WHERE id > 100";
    assert_eq!(schema.lines(confirmed).await, ["true"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn two_sign_ups_at_once_cant_have_one_name() {
    let server = invite_only(&Letters::default()).await;
    let (one, other) = tokio::join!(
        sign_up(&server, "made-up-invite"),
        sign_up(&server, "made-up-invite")
    );
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409]);
    assert_eq!(server.schema.lines(INVITE).await, ["1 true"]);
    server.stop().await.remove().await;
}

/// The pictures are looked at before the name.
#[tokio::test]
async fn a_picture_that_cant_be_read_is_told_before_a_name_that_is_taken() {
    let server = Running::new("", &[]).await;
    let token = access_token(1, KEY, (Utc::now(), 5));
    let both = json!({ "username": "seed_fresh", "avatar_b64": "bm8gcGljdHVyZQ==" }).to_string();
    let answer = server.ask("PATCH /auth/profile", &token, &both).await;
    let told = br#"{"detail":"Could not read that image file"}"#.as_slice();
    assert_eq!((answer.status, answer.body.as_slice()), (422, told));
    server.stop().await.remove().await;
}

/// A text too long to be a name is refused like any name nobody has, and counted like one.
#[tokio::test]
async fn a_name_of_endless_length_is_answered_like_an_unknown_one() {
    let server = Running::new("", &[]).await;
    let mut told = Vec::new();
    for name in ["nobody".to_owned(), "a".repeat(900_000)] {
        let form = json!({ "username": name, "password": PASSWORD }).to_string();
        let mut answers = Vec::new();
        for _ in 0..6 {
            let answer = server
                .ask("POST /auth/resend-confirmation", "", &form)
                .await;
            answers.push((answer.status, answer.body));
        }
        told.push(answers);
    }
    let statuses: Vec<_> = told[0].iter().map(|(status, _)| *status).collect();
    assert_eq!(statuses, [401, 401, 401, 401, 401, 429]);
    assert!(told[0] == told[1], "the two are told apart");
    server.stop().await.remove().await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:24:23.094882
+ Revised: 	2026/12/27 21:29:39.127355
*/

//! What the server says to its log while a test runs, and what it must never say.

use std::sync::{Arc, Mutex, Once};

use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

use super::browser::{API_TOKEN, header};
use super::phones::{Phone, pairing_code};
use super::site::form;
use super::{Browser, server};

/// The lines so far. A test and its server share a thread, so they are only its own.
#[derive(Clone, Default)]
pub struct Heard(Arc<Mutex<Vec<String>>>);

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, _field: &Field, value: &dyn std::fmt::Debug) {
        self.0 = format!("{}{value:?}", self.0);
    }
}

impl<S: Subscriber> Layer<S> for Heard {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut line = Line(String::new());
        event.record(&mut line);
        self.0.lock().expect("the lines").push(line.0);
    }
}

/// Every thread listens from the first `Heard` on, to nothing. Otherwise a line first reached by a test that doesn't
/// listen is marked as wanted by nobody, and the test that does listen misses it.
static EVERY_THREAD: Once = Once::new();

impl Heard {
    pub fn listen() -> (Self, DefaultGuard) {
        EVERY_THREAD.call_once(|| {
            tracing::subscriber::set_global_default(tracing_subscriber::registry())
                .expect("no other listener for every thread");
        });
        let heard = Self::default();
        let lines = tracing_subscriber::registry().with(heard.clone());
        (heard, tracing::subscriber::set_default(lines))
    }

    /// The lines with this in them.
    pub fn with(&self, part: &str) -> Vec<String> {
        let lines = self.0.lock().expect("the lines");
        let found = lines.iter().filter(|line| line.contains(part));
        found.cloned().collect()
    }

    /// None of these was said.
    pub fn keeps(&self, secrets: &[&str]) {
        for secret in secrets {
            assert!(secret.len() > 8 && self.with(secret).is_empty(), "{secret}");
        }
    }
}

#[tokio::test]
async fn every_changed_setting_leaves_a_line_with_who_changed_it() {
    let server = server("UPDATE users SET email_confirmed = (id > 2)").await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/settings";
    let on = "&email_confirmation_enabled=1";
    browser.post(page, &form(&browser, on).await).await;
    let (heard, _guard) = Heard::listen();
    let changed = "&trust_proxy_headers=1&exempt_ips=192.0.2.7";
    for _ in 0..2 {
        browser.post(page, &form(&browser, changed).await).await;
    }
    let lines = [
        "admin=seed_code disabled email confirmation: bulk-confirmed 2 accounts",
        "admin=seed_code changed site setting email_confirmation_enabled: true -> false",
        "admin=seed_code changed site setting trust_proxy_headers: false -> true",
        "admin=seed_code changed site setting exempt_ips: [] -> [\"192.0.2.7\"]",
    ];
    assert_eq!(heard.with("admin="), lines, "once each");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn what_an_admin_does_to_an_account_is_written_down() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let (heard, _guard) = Heard::listen();
    for (action, brings, line) in [
        ("ban", "reason=spam", "banned user id=1"),
        ("unban", "", "unbanned user id=1"),
        (
            "whitelist-review",
            "",
            "added user id=1 to reviewer whitelist",
        ),
        ("verify", "", "verified user id=1"),
        ("premium", "days=30", "granted premium to user id=1 (until"),
        (
            "password",
            "new_password=not-for-the-log",
            "reset password for user id=1",
        ),
        ("delete", "", "deleted user id=1"),
    ] {
        let answer = browser
            .post(&format!("/admin/users/1/{action}"), brings)
            .await;
        assert_eq!(answer.status, 303, "{action}");
        assert_eq!(
            heard.with(&format!("admin=seed_code {line}")).len(),
            1,
            "{action}"
        );
    }
    heard.keeps(&["not-for-the-log", "seed_plain"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn nothing_that_opens_a_door_is_written_down() {
    let server = server("").await;
    let (heard, _guard) = Heard::listen();
    let stranger = Browser::new(&server);
    let typed = "username=typed-by-mistake&password=typed-too";
    stranger.post("/admin/login", typed).await;
    let bearer = format!("Authorization: Bearer {API_TOKEN}\r\n");
    let gone = "POST /admin/app-releases/1/delete";
    assert_eq!(stranger.send(gone, &bearer, "").await.status, 404);
    let browser = Browser::admin(&server).await;
    browser.post("/admin/invites/create", "").await;
    let invite = server.schema.lines("SELECT code FROM invite_codes").await;
    for action in [
        "revoke",
        "restore",
        "restore-expiry",
        "reset-uses",
        "delete",
    ] {
        let page = format!("/admin/invites/1/{action}");
        browser.post(&page, "").await;
    }
    let session = browser.cookie.borrow().clone();
    let secrets = [
        "typed-by-mistake",
        "typed-too",
        API_TOKEN,
        &invite[0],
        &session,
    ];
    heard.keeps(&secrets);
    assert_eq!(heard.with("revoked invite id=1").len(), 1);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn nothing_that_makes_a_phone_an_admin_is_written_down() {
    let server = server("").await;
    let (heard, _guard) = Heard::listen();
    let browser = Browser::admin(&server).await;
    let (code, mut phone) = (pairing_code(&browser).await, Phone::new(7));
    assert_eq!(phone.pair(&server, &code).await, 200);
    let challenge = phone.challenge(&server).await;
    let opened = phone.answer(&server, (&challenge, "renar.test:8443")).await;
    let session = header(&opened, "set-cookie").split(';').next();
    let session = session.unwrap_or_default();
    heard.keeps(&[
        &code,
        &challenge,
        session.trim_start_matches("renar_admin="),
    ]);
    for line in ["paired phone", "signed in with phone"] {
        assert_eq!(heard.with(line).len(), 1, "{line}");
    }
    server.stop().await.remove().await;
}

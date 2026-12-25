/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:05:47.333515
+ Revised: 	2026/12/25 21:08:14.656322
*/

//! Signing in to the panel, and what ends a session.

use super::browser::{fresh_code, header, text};
use super::{Browser, server};
use crate::around::nobody;
use crate::running::Running;

const EMPTY: &str = "";

#[tokio::test]
async fn an_admin_signs_in_with_a_password_and_a_code() {
    let server = server(EMPTY).await;
    let browser = Browser::new(&server);
    let sent = browser.get("/admin/devices?page=2").await;
    let to = "/admin/login?next=%2Fadmin%2Fdevices%3Fpage%3D2";
    assert_eq!((sent.status, header(&sent, "location")), (303, to));
    let asked = text(&browser.get(to).await);
    assert!(asked.contains(r#"name="next" value="/admin/devices?page=2""#));
    let first = browser.sign_in("Seed_Code").await;
    let to = "/admin/login/code?next=%2Fadmin";
    assert_eq!((first.status, header(&first, "location")), (303, to));
    let cookie = header(&first, "set-cookie");
    assert!(cookie.ends_with("; HttpOnly; Max-Age=28800; Path=/admin; SameSite=strict"));
    // The first step alone opens nothing but the second.
    assert_eq!(browser.get("/admin").await.status, 303);
    assert_eq!(header(&browser.get("/admin/login").await, "location"), to);
    assert!(text(&browser.get(to).await).contains("<strong>seed_code</strong>"));
    let code = fresh_code(&server).await;
    let form = format!("code={code}&next=//evil.example.com");
    let second = browser.post("/admin/login/code", &form).await;
    assert_eq!(
        (second.status, header(&second, "location")),
        (303, "/admin")
    );
    let panel = browser.get("/admin").await;
    assert_eq!(panel.status, 200);
    assert!(text(&panel).contains("Control Panel"));
    let out = browser.post("/admin/logout", "").await;
    assert_eq!(
        (out.status, header(&out, "location")),
        (303, "/admin/login")
    );
    assert!(header(&out, "set-cookie").contains("Max-Age=0"));
    assert_eq!(browser.get("/admin").await.status, 303);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn every_wrong_password_gets_one_answer_and_counts_as_an_offence() {
    let server = server("UPDATE users SET banned = true WHERE id = 10").await;
    let browser = Browser::new(&server);
    // One without a role, one that is suspended, one that isn't there, and a wrong password.
    let forms = [
        "username=seed_plain&password=correct+horse+1",
        "username=seed_role&password=correct+horse+1",
        "username=%3Cb%3E&password=correct+horse+1",
        "username=seed_code&password=wrong",
        "username=seed_code",
    ];
    for form in forms {
        let answer = browser.post("/admin/login", form).await;
        assert_eq!((answer.status, header(&answer, "set-cookie")), (401, ""));
        let page = text(&answer);
        assert!(page.contains("Wrong username or password.") && !page.contains("<b>"));
    }
    let endless = format!("username={}&password=x", "a".repeat(900_000));
    assert_eq!(browser.post("/admin/login", &endless).await.status, 401);
    let strikes = server
        .schema
        .lines("SELECT count || reason FROM strikes")
        .await;
    assert_eq!(strikes.len(), 1);
    assert!(strikes[0].contains('6') && strikes[0].contains("admin login failed"));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_code_is_good_once_and_a_wrong_one_is_an_offence() {
    let server = server(EMPTY).await;
    let browser = Browser::new(&server);
    browser.sign_in("seed_code").await;
    let first_step = browser.cookie.borrow().clone();
    let code = format!("code={}", fresh_code(&server).await);
    assert_eq!(browser.post("/admin/login/code", &code).await.status, 303);
    *browser.cookie.borrow_mut() = first_step.clone();
    let again = browser.post("/admin/login/code", &code).await;
    assert!(again.status == 401 && text(&again).contains("That code was just used."));
    let strikes = "SELECT count::text FROM strikes";
    assert!(server.schema.lines(strikes).await.is_empty());
    let wrong = browser.post("/admin/login/code", "code=abc").await;
    assert!(wrong.status == 401 && text(&wrong).contains("Wrong code."));
    assert_eq!(server.schema.lines(strikes).await.len(), 1);
    let lost = "code=ABCD-EFGH-JKMN";
    let recovered = browser.post("/admin/login/code", lost).await;
    assert_eq!(header(&recovered, "location"), "/admin/security?used=1");
    let page = text(&browser.get("/admin/security?used=1").await);
    assert!(page.contains("You signed in with a recovery code. 2 left."));
    *browser.cookie.borrow_mut() = first_step;
    assert_eq!(browser.post("/admin/login/code", lost).await.status, 401);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_account_without_an_authenticator_sets_one_up_first() {
    let server = server(EMPTY).await;
    let browser = Browser::new(&server);
    let first = browser.sign_in("seed_role").await;
    assert_eq!(header(&first, "location"), "/admin/enrol");
    assert_eq!(browser.get("/admin/devices").await.status, 303);
    let page = browser.get("/admin/enrol").await;
    assert_eq!(
        (page.status, header(&page, "cache-control")),
        (200, "no-store, no-transform")
    );
    let shown = text(&page);
    let secret = shown.split(r#"<div class="secret">"#).nth(1);
    let secret = secret
        .and_then(|rest| rest.split('<').next())
        .expect("a secret");
    assert!(
        text(&browser.get("/admin/enrol").await).contains(secret),
        "the same again"
    );
    let wrong = browser.post("/admin/enrol", "code=1").await;
    assert!(wrong.status == 401 && text(&wrong).contains(secret));
    let code = renar_model_auth::current_code(secret, chrono::Utc::now()).expect("a code");
    let done = browser.post("/admin/enrol", &format!("code={code}")).await;
    assert_eq!(
        (done.status, header(&done, "cache-control")),
        (200, "no-store, no-transform")
    );
    assert_eq!(text(&done).matches(r#"<span class="rc-n">"#).count(), 10);
    assert_eq!(browser.get("/admin").await.status, 200);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_session_ends_with_what_it_depends_on() {
    let server = server(EMPTY).await;
    let endings = [
        ("password_hash = 'another'", "password_hash = ban_reason"),
        ("banned = true", "banned = false"),
        (
            "deletion_requested_at = now()",
            "deletion_requested_at = NULL",
        ),
    ];
    for (change, back) in endings {
        let hash = "UPDATE users SET ban_reason = password_hash WHERE id = 9";
        server.schema.run(hash).await;
        let browser = Browser::admin(&server).await;
        assert_eq!(browser.get("/admin").await.status, 200);
        let change = format!("UPDATE users SET {change} WHERE id = 9");
        server.schema.run(&change).await;
        assert_eq!(browser.get("/admin").await.status, 303, "{change}");
        let back = format!("UPDATE users SET {back} WHERE id = 9");
        server.schema.run(&back).await;
    }
    let browser = Browser::admin(&server).await;
    let version = "UPDATE user_authenticators SET version = version + 1";
    server.schema.run(version).await;
    assert_eq!(browser.get("/admin").await.status, 303);
    let browser = Browser::admin(&server).await;
    let demote = "UPDATE admin_accounts SET role = 'moderator' WHERE user_id = 9";
    server.schema.run(demote).await;
    assert_eq!(browser.get("/admin").await.status, 303);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_apps_token_is_no_session_and_another_site_cant_send_a_form() {
    let server = server(EMPTY).await;
    let browser = Browser::new(&server);
    let token = renar_model_auth::access_token(9, crate::running::KEY, (chrono::Utc::now(), 5));
    *browser.cookie.borrow_mut() = token;
    assert_eq!(browser.get("/admin").await.status, 303);
    let browser = Browser::admin(&server).await;
    let form = "POST /admin/security/recovery-codes";
    // The panel's own page, whose code is wrong, and pages of a site beside it, another port,
    // another scheme and nowhere.
    for (origin, status) in [
        ("http://renar.test:8443", 401),
        ("https://renar.test:8443", 403),
        ("http://renar.test", 403),
        ("http://www.renar.test:8443", 403),
        ("https://evil.example.com", 403),
        ("null", 403),
    ] {
        let origin = format!("Origin: {origin}\r\n");
        assert_eq!(
            browser.send(form, &origin, "").await.status,
            status,
            "{origin}"
        );
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn behind_https_the_session_stays_there() {
    let trusted = [
        ("ABUSE_GUARD_ENABLED", "false"),
        ("TRUST_PROXY_HEADERS", "true"),
    ];
    let server = Running::with((nobody(), ""), &trusted).await;
    let browser = Browser::new(&server);
    let form = "username=seed_role&password=correct+horse+1";
    let kind = "Content-Type: application/x-www-form-urlencoded\r\n";
    let sign_in = "POST /admin/login";
    for (proxy, flags) in [
        ("X-Forwarded-Proto: https\r\n", "; SameSite=strict; Secure"),
        (
            "X-Forwarded-Proto: http\r\n",
            "; Path=/admin; SameSite=strict",
        ),
    ] {
        let more = format!("{kind}{proxy}");
        let answer = browser.send(sign_in, &more, form).await;
        let cookie = header(&answer, "set-cookie");
        assert!(
            cookie.contains("; HttpOnly; ") && cookie.ends_with(flags),
            "{cookie}"
        );
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn without_any_role_the_panel_is_closed() {
    let nobody_has_one = "DELETE FROM admin_accounts";
    let server = Running::beside(nobody(), nobody_has_one).await;
    let browser = Browser::new(&server);
    for path in [
        "/admin",
        "/admin/login",
        "/admin/login/code",
        "/admin/enrol",
        "/admin/devices",
    ] {
        let answer = browser.get(path).await;
        assert_eq!(answer.status, 503, "{path}");
        assert!(text(&answer).contains("Admin panel not configured"));
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn new_recovery_codes_need_a_code_and_a_slip_is_no_offence() {
    let server = server(EMPTY).await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/security/recovery-codes";
    let hashes = "SELECT code_hash FROM authenticator_recovery_codes ORDER BY 1";
    let before = server.schema.lines(hashes).await;
    let wrong = browser.post(page, "code=000").await;
    assert!(wrong.status == 401 && text(&wrong).contains("Wrong code."));
    // A recovery code signs in, but confirms nothing.
    assert_eq!(browser.post(page, "code=abcd-efgh-jkmn").await.status, 401);
    assert_eq!(server.schema.lines(hashes).await, before);
    assert!(
        server
            .schema
            .lines("SELECT 1 FROM strikes")
            .await
            .is_empty()
    );
    let code = fresh_code(&server).await;
    let done = browser.post(page, &format!("code={code}")).await;
    assert_eq!(
        (done.status, header(&done, "cache-control")),
        (200, "no-store, no-transform")
    );
    assert!(text(&done).contains(r#"id="rc-download""#));
    assert_eq!(server.schema.lines(hashes).await.len(), 10);
    server.stop().await.remove().await;
}

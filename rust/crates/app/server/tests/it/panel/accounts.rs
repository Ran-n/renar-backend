/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:25:34.909508
+ Revised: 	2026/12/28 15:01:07.242898
*/

//! What an admin changes in an account, and closing one.

use super::browser::{Browser, header, server, text};
use crate::running::Answer;

pub fn went_to(answer: &Answer, page: &str) {
    assert_eq!((answer.status, header(answer, "location")), (303, page));
}

pub fn refused(answer: &Answer, status: u16, why: &str) {
    assert_eq!(
        (answer.status, text(answer)),
        (status, format!("{{\"detail\":\"{why}\"}}"))
    );
}

#[tokio::test]
async fn what_people_wrote_is_escaped_everywhere() {
    let odd = "UPDATE users SET username = '<i>\"x', username_key = '<i>\"x' WHERE id = 1;
        UPDATE titles SET title = '<u>it</u>'";
    let server = server(odd).await;
    let browser = Browser::admin(&server).await;
    for page in [
        "/admin/users",
        "/admin/users/1",
        "/admin/users/1/endpoints",
        "/admin/comments",
    ] {
        let shown = browser.get(page).await;
        let shown = (shown.status, text(&shown));
        assert_eq!(shown.0, 200, "{page}");
        assert!(
            !shown.1.contains("<i>") && !shown.1.contains("<u>it"),
            "{page}"
        );
    }
    let page = text(&browser.get("/admin/users/1").await);
    assert!(page.contains("&lt;i&gt;&quot;x"));
    // In the question of a form it is a JavaScript string inside of an attribute.
    assert!(page.contains("return confirm(&quot;Ban [&lt;i&gt;\\&quot;x]? They will"));
    server.stop().await.remove().await;
}

/// A code proves the address it was mailed to: once an admin wrote another, none is left, nor the
/// address the account was moving to.
#[tokio::test]
async fn another_address_ends_the_codes_of_the_one_before() {
    let coded = "UPDATE users SET pending_email = 'wanted@example.org' WHERE id = 1;
        INSERT INTO email_confirmation_codes
            (user_id, code_hash, purpose, created_at, expires_at)
        SELECT 1, 'x', purpose, now(), now() + interval '1 hour'
        FROM unnest(ARRAY['register', 'change_authorize', 'change_confirm']) purpose";
    let server = server(coded).await;
    let browser = Browser::admin(&server).await;
    let left = "SELECT concat_ws(' ', email, pending_email, (SELECT count(*)
        FROM email_confirmation_codes WHERE user_id = 1 AND consumed_at IS NULL))
        FROM users WHERE id = 1";
    let page = "/admin/users/1";
    let edit = "/admin/users/1/edit";
    went_to(&browser.post(edit, "username=renamed").await, page);
    let before = "seed_plain@example.com wanted@example.org 3";
    assert_eq!(server.schema.lines(left).await, [before]);
    went_to(&browser.post(edit, "email=other@example.org").await, page);
    assert_eq!(server.schema.lines(left).await, ["other@example.org 0"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_renamed_account_keeps_the_rules_of_signing_up() {
    let held = "INSERT INTO released_usernames (username, username_key, released_at)
        VALUES ('Gone', 'gone', now())";
    let server = server(held).await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/users/1/edit";
    let long = format!("username={}", "a".repeat(51));
    let wrong = [
        ("username=ab", 422, "Username must be 3-50 characters"),
        (long.as_str(), 422, "Username must be 3-50 characters"),
        ("username=a%40b.c", 422, "Username must not contain @"),
        ("username=SEED_FULL", 409, "Username already taken"),
        ("username=gone", 409, "Username already taken"),
        // The key of a name has no spaces, and that of an address no look-alike letters.
        ("username=seed+_full", 409, "Username already taken"),
        ("email=nobody", 422, "Invalid email address"),
        ("email=seed_full%40example.com", 409, "Email already taken"),
        (
            "email=seed_c%D0%BEde%40example.com",
            409,
            "Email already taken",
        ),
        (
            "username=new+name&reason=no_breach",
            422,
            "That reason doesn't fit this decision",
        ),
        (
            "username=new+name&reason=whim",
            422,
            "Pick a reason for this decision",
        ),
    ];
    for (form, status, why) in wrong {
        refused(&browser.post(page, form).await, status, why);
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_edit_changes_only_what_it_brings() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/users/1/edit";
    let name = "SELECT username || ' ' || email FROM users WHERE id = 1";
    let before = server.schema.lines(name).await;
    // Another spelling of its own name is free, and an empty field changes nothing.
    went_to(
        &browser.post(page, "username=Seed_Plain&email=").await,
        "/admin/users/1",
    );
    let after = server.schema.lines(name).await;
    assert_eq!(after[0], before[0].replacen("seed_plain", "Seed_Plain", 1));
    assert!(
        server
            .schema
            .lines("SELECT 1 FROM moderation_decisions")
            .await
            .is_empty()
    );
    went_to(
        &browser.post(page, "email=+New%40Example.com+").await,
        "/admin/users/1",
    );
    assert!(server.schema.lines(name).await[0].ends_with(" new@example.com"));
    // It is read as the sign-up reads it.
    let typed = "email=Jose%CC%81%40xn--bcher-kva.example";
    went_to(&browser.post(page, typed).await, "/admin/users/1");
    let kept = " jos\u{e9}@b\u{fc}cher.example";
    assert!(server.schema.lines(name).await[0].ends_with(kept));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_new_password_ends_the_sessions_and_cuts_the_phones_off() {
    let phone = "INSERT INTO admin_devices (user_id, name, public_key, created_at)
        VALUES (10, 'a phone', '', now())";
    let server = server(phone).await;
    let moderator = Browser::moderator(&server).await;
    let browser = Browser::admin(&server).await;
    let page = "/admin/users/10/password";
    let why = "Password must be 8-72 characters";
    refused(&browser.post(page, "new_password=short").await, 422, why);
    let long = format!("new_password={}", "%C3%A9".repeat(37));
    refused(&browser.post(page, &long).await, 422, why);
    assert_eq!(moderator.get("/admin").await.status, 200);
    went_to(
        &browser.post(page, "new_password=another+horse").await,
        "/admin/users/10",
    );
    assert_eq!(moderator.get("/admin").await.status, 303);
    assert!(
        server
            .schema
            .lines("SELECT 1 FROM admin_devices")
            .await
            .is_empty()
    );
    server.stop().await.remove().await;
}

/// A title, two comments of account 1 (one that account 2 answered, one alone), and a comment of
/// account 3 that account 1 answered.
const TALK: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Salt Roads', now(), now());
    INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (11, 1, 1, NULL, 'asked', now()), (12, 2, NULL, 11, 'answered', now()),
            (13, 1, 1, NULL, 'alone', now()), (14, 3, 1, NULL, 'other', now()),
            (15, 1, NULL, 14, 'reply', now());";

#[tokio::test]
async fn an_account_goes_with_everything_but_what_others_answered() {
    let server = server(TALK).await;
    let exports = server.folder.join("media/exports");
    std::fs::create_dir_all(&exports).expect("a folder");
    std::fs::write(exports.join("1.7z"), "its data").expect("a file");
    let browser = Browser::admin(&server).await;
    went_to(
        &browser.post("/admin/users/1/delete", "").await,
        "/admin/users",
    );
    assert!(!exports.join("1.7z").exists());
    let count = |what: &'static str| server.schema.lines(what);
    assert!(count("SELECT 1 FROM users WHERE id = 1").await.is_empty());
    let held = "SELECT username FROM released_usernames";
    assert_eq!(count(held).await, ["seed_plain"]);
    // Not a measure, so nothing is recorded.
    assert!(count("SELECT 1 FROM moderation_decisions").await.is_empty());
    let left = "SELECT id || ':' || coalesce(user_id, 0) || ':' || text FROM comments ORDER BY id";
    assert_eq!(count(left).await, ["11:0:", "12:2:answered", "14:3:other"]);
    let gone = browser.post("/admin/users/1/delete", "").await;
    refused(&gone, 404, "User not found");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_last_admin_stays() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let why = "seed_code: it is the last admin account; grant another admin first";
    for page in ["/admin/users/9/delete", "/admin/users/9/ban"] {
        refused(&browser.post(page, "reason=spam").await, 409, why);
    }
    let another =
        "INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (1, 'admin', now())";
    server.schema.run(another).await;
    went_to(
        &browser.post("/admin/users/9/delete", "").await,
        "/admin/users",
    );
    assert_eq!(
        browser.get("/admin").await.status,
        303,
        "its session goes too"
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_number_too_large_for_an_account_is_refused_as_such() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    for number in ["2147483648", "9223372036854775807"] {
        for call in [
            "GET /admin/users/{}",
            "POST /admin/users/{}/verify",
            "GET /admin/comments?user_id={}",
        ] {
            let answer = browser.send(&call.replace("{}", number), "", "").await;
            assert_eq!(answer.status, 422, "{call} {number}");
        }
    }
    refused(
        &browser.get("/admin/users/2147483647").await,
        404,
        "User not found",
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_moderator_sees_no_form_that_they_may_not_send() {
    let server = server("").await;
    let page = |answer| text(&answer);
    let admin = page(Browser::admin(&server).await.get("/admin/users/1").await);
    let moderator = page(
        Browser::moderator(&server)
            .await
            .get("/admin/users/1")
            .await,
    );
    for form in [
        "/users/1/edit\"",
        "/users/1/password\"",
        "/users/1/delete\"",
        "/users/1/premium\"",
    ] {
        assert!(admin.contains(form), "{form}");
        assert!(!moderator.contains(form), "{form}");
    }
    assert!(moderator.contains("seed_plain"));
    server.stop().await.remove().await;
}

/// The row of an account in the list, by its id.
fn row_of(page: &str, id: i32) -> &str {
    let link = format!("/admin/users/{id}\"");
    let row = page.split("<tr>").find(|row| row.contains(&link));
    row.expect("its row")
}

#[tokio::test]
async fn a_moderator_sees_no_link_to_what_they_may_not_do() {
    let called = "DELETE FROM endpoint_stats;
        INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
            VALUES (1, 'GET', '/media', 3, now());
        INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (2, 'moderator', now());
        UPDATE users SET banned = true WHERE id = 2";
    let server = server(called).await;
    let (admin, moderator) = (
        Browser::admin(&server).await,
        Browser::moderator(&server).await,
    );
    let at = "/admin/users/1/endpoints";
    let whole = text(&moderator.get("/admin/users").await);
    let (own, other) = (row_of(&whole, 1), row_of(&whole, 2));
    assert!(own.contains("Ban&hellip;") && !whole.contains("Delete&hellip;"));
    assert!(!other.contains("/unban"), "an account with a role: {other}");
    let shown = text(&moderator.get(at).await);
    assert!(shown.contains("/media") && !shown.contains("/usage/endpoint"));
    let whole = text(&admin.get("/admin/users").await);
    let row = row_of(&whole, 1);
    assert!(row.contains("Ban&hellip;") && row.contains("Delete&hellip;"));
    assert!(row_of(&whole, 2).contains("/unban"));
    assert!(text(&admin.get(at).await).contains("/usage/endpoint?method=GET"));
    server.stop().await.remove().await;
}

/// Every column that a click sorts has a button, which the keyboard reaches.
#[tokio::test]
async fn every_sorted_column_has_a_button() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    for (page, count) in [("/admin/users", 9), ("/admin/invites", 6)] {
        let shown = text(&browser.get(page).await);
        let columns: Vec<&str> = shown.split("<th data-col=").skip(1).collect();
        assert_eq!(columns.len(), count, "{page}");
        for column in columns {
            let head = column.split("</th>").next().unwrap_or_default();
            assert!(head.contains("aria-sort=\"none\""), "{head}");
            assert!(head.contains("<button type=\"button\""), "{head}");
        }
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn premium_and_the_check_mark_come_and_go() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let own = "/admin/users/1";
    let state = "SELECT coalesce(premium_until::text, '-') || verified FROM users WHERE id = 1";
    for months in ["0", "-1", "x", ""] {
        let answer = browser
            .post(&format!("{own}/premium"), &format!("days={months}"))
            .await;
        assert_eq!(answer.status, 422, "{months}");
    }
    let before = server.schema.lines(state).await;
    assert_eq!(before, ["-false"]);
    went_to(
        &browser.post(&format!("{own}/premium"), "days=30").await,
        own,
    );
    went_to(&browser.post(&format!("{own}/verify"), "").await, own);
    let given = server.schema.lines(state).await;
    assert!(given[0].ends_with("true") && !given[0].starts_with('-'));
    went_to(
        &browser.post(&format!("{own}/premium/revoke"), "").await,
        own,
    );
    went_to(&browser.post(&format!("{own}/unverify"), "").await, own);
    server.stop().await.remove().await;
}

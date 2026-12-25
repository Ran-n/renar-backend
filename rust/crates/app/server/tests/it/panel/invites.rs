/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:09.381533
+ Revised: 	2026/12/25 18:39:09.381533
*/

//! Invite codes, from the page that shows a new one to the sign-up that uses it.

use super::accounts::{refused, went_to};
use super::browser::{Browser, header, server, text};
use crate::running::Answer;

#[tokio::test]
async fn a_new_code_is_shown_once_and_never_in_an_address() {
    let server = server("").await;
    let browser = Browser::admin(&server).await;
    let create = "/admin/invites/create";
    for (form, why) in [
        ("max_uses=x&expires_at=y", "max_uses must be a whole number"),
        ("max_uses=0", "max_uses must be at least 1"),
        ("expires_at=y", "Invalid expires_at format"),
    ] {
        refused(&browser.post(create, form).await, 422, why);
    }
    let answer = browser
        .post(create, "max_uses=2&expires_at=2999-01-02T03%3A04%3A05.000Z")
        .await;
    let page = header(&answer, "location").to_owned();
    assert!(answer.status == 303 && page.starts_with("/admin/invites?shown="));
    let made = "SELECT code || ' ' || created_by_admin || ' ' || max_uses || ' ' || extract(year FROM expires_at)
        FROM invite_codes";
    let made = server.schema.lines(made).await.remove(0);
    let (code, rest) = made.split_once(' ').expect("a code");
    assert_eq!((code.len(), rest), (14, "seed_code 2 2999"));
    assert!(!page.contains(code));
    let shown = format!("<span class=\"just-generated-code\">{code}</span>");
    assert!(text(&browser.get(&page).await).contains(&shown));
    let again = text(&browser.get(&page).await);
    assert!(!again.contains("just-generated-code\">") && again.contains(code));
    server.stop().await.remove().await;
}

/// A code that ran out of time and of uses.
const MADE: &str = "INSERT INTO invite_codes (id, code, max_uses, uses, expires_at, revoked,
        created_at, created_by_admin)
    VALUES (41, 'the-code', 3, 3, now() - interval '1 day', false, now(), '<i>x')";
const LIST: &str = "/admin/invites";

/// Does something with that code.
async fn act(browser: &Browser<'_>, action: &str, form: &str) -> Answer {
    let page = format!("/admin/invites/41/{action}");
    browser.post(&page, form).await
}

#[tokio::test]
async fn a_code_is_taken_back_renewed_and_removed() {
    let server = server(MADE).await;
    let browser = Browser::admin(&server).await;
    let state = "SELECT revoked || ' ' || uses || ' ' || coalesce(expires_at::date::text, 'ever')
        FROM invite_codes";
    let form = "expires_at=2999-01-02";
    went_to(&act(&browser, "restore-expiry", form).await, LIST);
    assert_eq!(server.schema.lines(state).await, ["false 0 2999-01-02"]);
    let form = "expires_at=";
    went_to(&act(&browser, "restore-expiry", form).await, LIST);
    server.schema.run("UPDATE invite_codes SET uses = 2").await;
    went_to(&act(&browser, "revoke", "").await, LIST);
    assert_eq!(server.schema.lines(state).await, ["true 2 ever"]);
    went_to(&act(&browser, "restore", "").await, LIST);
    went_to(&act(&browser, "reset-uses", "").await, LIST);
    assert_eq!(server.schema.lines(state).await, ["false 0 ever"]);
    went_to(&act(&browser, "delete", "").await, LIST);
    assert!(server.schema.lines(state).await.is_empty());
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_code_that_isnt_there_is_told_before_anything_else() {
    let server = server(MADE).await;
    let browser = Browser::admin(&server).await;
    let page = text(&browser.get(LIST).await);
    assert!(page.contains("&lt;i&gt;x") && !page.contains("<i>x"));
    let form = "expires_at=soon";
    let answer = act(&browser, "restore-expiry", form).await;
    refused(&answer, 422, "Invalid expires_at format");
    server.schema.run("DELETE FROM invite_codes").await;
    for action in [
        "revoke",
        "restore",
        "restore-expiry",
        "reset-uses",
        "delete",
    ] {
        let answer = act(&browser, action, form).await;
        refused(&answer, 404, "Invite code not found");
    }
    let large = browser.post("/admin/invites/2147483648/revoke", "").await;
    assert_eq!(large.status, 422);
    server.stop().await.remove().await;
}

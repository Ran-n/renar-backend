/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.010987
+ Revised: 	2026/12/25 21:08:14.453837
*/

//! What the server people run doesn't answer.

use chrono::{TimeDelta, Utc};
use renar_model_auth::access_token;

use crate::running::{KEY, Running};

/// The test-only routes of `crates/tools/contract-server` and of the Python tests.
const TEST_ONLY: [&str; 18] = [
    "POST /_contract/reset",
    "POST /_contract/stop",
    "GET /_contract/mail_code",
    "POST /_contract/site_settings",
    "POST /_contract/invite",
    "POST /_contract/ban/seed_plain",
    "POST /_contract/age_account/seed_plain?days=8",
    "POST /_itest/confirm_email/seed_fresh",
    "POST /_itest/set_premium/seed_plain",
    "POST /_itest/whitelist_reviewer/seed_plain",
    "POST /_itest/make_tester/seed_plain",
    "POST /_itest/grant_role/seed_plain?role=admin",
    "POST /_itest/seed_authenticator/seed_plain",
    "GET /_itest/authenticator_code/seed_code",
    "POST /_itest/reset_authenticator_step/seed_code",
    "POST /_itest/seed_notification/seed_plain",
    "POST /_itest/set_next_episode/1",
    "POST /_itest/set_episodes/1",
];

/// No setting turns them on: neither the words another program might use for it, nor a request
/// that says it is a test.
#[tokio::test]
async fn the_test_only_routes_arent_there() {
    let wishes = [
        ("ABUSE_GUARD_ENABLED", "false"),
        ("RENAR_CONTRACT", "1"),
        ("RENAR_TEST_MODE", "1"),
        ("RENAR_ITEST", "1"),
    ];
    let server = Running::new("", &wishes).await;
    for call in TEST_ONLY {
        let answer = server.ask(call, "", "{}").await;
        assert_eq!(
            (answer.status, answer.body.as_slice()),
            (404, br#"{"detail":"Not Found"}"#.as_slice()),
            "{call}"
        );
    }
    let schema = server.stop().await;
    let roles = schema.lines("SELECT user_id::text FROM admin_accounts");
    assert_eq!(roles.await, ["10"], "nobody got a role");
    schema.remove().await;
}

/// The refusal comes before the body is read, and must reach a caller who is still sending it.
#[tokio::test]
async fn a_long_body_nobody_wants_doesnt_hide_the_refusal() {
    let server = Running::new("", &[]).await;
    let long = format!("{{\"language\":\"{}\"}}", "x".repeat(8 * 1024 * 1024));
    let answer = server.ask("PATCH /auth/profile", "no-token", &long).await;
    assert_eq!(answer.status, 413);
    let answer = server.ask("POST /nowhere", "", &long).await;
    assert_eq!(answer.status, 404);
    server.stop().await.remove().await;
}

fn picture(length: usize) -> String {
    format!(r#"{{"avatar_b64":"{}"}}"#, "A".repeat(length))
}

/// Only the routes of pictures take more than 1 MB, and only from someone with a token.
#[tokio::test]
async fn a_long_body_is_taken_where_pictures_are_sent() {
    let server = Running::new("", &[]).await;
    let token = access_token(1, KEY, (Utc::now(), 5));
    let long = picture(7_000_000);
    let answer = server.ask("PATCH /auth/profile", &token, &long).await;
    // Looked at, and found to be no picture.
    let told = br#"{"detail":"Could not read that image file"}"#.as_slice();
    assert_eq!((answer.status, answer.body.as_slice()), (422, told));
    let too_large = br#"{"detail":"Request body too large"}"#.as_slice();
    let old = access_token(1, KEY, (Utc::now() - TimeDelta::hours(1), 5));
    for (call, token) in [
        ("POST /auth/register", ""),
        ("POST /lists", &token),
        ("PATCH /auth/profile", ""),
        ("PATCH /auth/profile", &old),
    ] {
        let refused = server.ask(call, token, &picture(1024 * 1024)).await;
        assert_eq!((refused.status, refused.body.as_slice()), (413, too_large));
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_body_of_endlessly_many_values_isnt_read() {
    let server = Running::new("", &[]).await;
    let body = format!("[{}0]", "0,".repeat(200_000));
    let refused = server.ask("POST /auth/register", "", &body).await;
    let told = br#"{"detail":"There was an error parsing the body"}"#.as_slice();
    assert_eq!((refused.status, refused.body.as_slice()), (400, told));
    server.stop().await.remove().await;
}

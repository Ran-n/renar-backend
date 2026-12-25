/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.010987
+ Revised: 	2026/12/25 15:41:04.534099
*/

//! What the server people run doesn't answer.

use crate::running::Running;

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
    assert_eq!(answer.status, 401);
    let answer = server.ask("POST /nowhere", "", &long).await;
    assert_eq!(answer.status, 404);
    server.stop().await.remove().await;
}

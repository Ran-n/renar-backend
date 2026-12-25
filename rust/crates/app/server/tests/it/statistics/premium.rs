/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:33.316289
+ Revised: 	2026/12/25 17:24:59.934795
*/

//! `/premium` where the contract's cases don't look: the columns, two changes at once, and who is
//! refused. None of these routes writes how long premium lasts.

use serde_json::{Value, json};

use super::{read, server, token};
use crate::running::Running;

const PREMIUM: &str = "UPDATE users SET premium_until = '2999-01-01T00:00:00Z' WHERE id IN (1, 3);";

async fn style(server: &Running, user: i32, body: &str) -> (u16, Value) {
    let answer = server.ask("PATCH /premium/style", &token(user), body).await;
    (answer.status, read(&answer))
}

#[tokio::test]
async fn two_changes_of_one_map_keep_both_keys() {
    let server = server(PREMIUM).await;
    for _ in 0..5 {
        style(&server, 1, r#"{"countdown_colors": null}"#).await;
        let (one, other) = tokio::join!(
            style(
                &server,
                1,
                r##"{"countdown_colors": {"urgent": "#111111"}}"##
            ),
            style(&server, 1, r##"{"countdown_colors": {"soon": "#222222"}}"##),
        );
        assert_eq!((one.0, other.0), (200, 200));
        let (_, me) = style(&server, 1, "{}").await;
        let both = json!({"urgent": "#111111", "soon": "#222222"});
        assert_eq!(me["countdown_colors"], both);
    }
    server.stop().await.remove().await;
}

/// The Python server's database layer writes JSON's `null` over a map that is cleared, and leaves
/// an empty column empty.
#[tokio::test]
async fn a_cleared_map_is_stored_as_the_python_server_stores_it() {
    let server = server(PREMIUM).await;
    let (_, me) = style(&server, 1, r#"{"status_colors": null, "ring_color": null}"#).await;
    assert_eq!(me["status_colors"], Value::Null);
    style(&server, 3, r##"{"status_colors": {"paused": "#111111"}}"##).await;
    let (_, me) = style(&server, 3, r#"{"status_colors": {"paused": null}}"#).await;
    assert_eq!(me["status_colors"], Value::Null);
    let schema = server.stop().await;
    let kept = "SELECT coalesce(status_colors::text, 'empty') FROM users
        WHERE id IN (1, 3) ORDER BY id";
    assert_eq!(schema.lines(kept).await, ["empty", "null"]);
    let paid = "SELECT DISTINCT extract(year FROM premium_until)::text FROM users
        WHERE id IN (1, 3)";
    assert_eq!(schema.lines(paid).await, ["2999"]);
    schema.remove().await;
}

#[tokio::test]
async fn every_problem_of_a_body_is_told_at_once() {
    let server = server(PREMIUM).await;
    let body = r#"{"name_color": 7, "countdown_colors": [], "status_colors": {"paused": 1}}"#;
    let (status, told) = style(&server, 1, body).await;
    let problem = |problem: &Value| format!("{} {}", problem["type"], problem["loc"]);
    let told: Vec<String> = told["detail"]
        .as_array()
        .expect("problems")
        .iter()
        .map(problem)
        .collect();
    let expected = [
        r#""string_type" ["body","name_color"]"#,
        r#""dict_type" ["body","countdown_colors"]"#,
        r#""string_type" ["body","status_colors","paused"]"#,
    ];
    assert_eq!((status, told), (422, expected.map(str::to_owned).to_vec()));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_verified_are_not_asked_and_a_lapsed_account_can_still_withdraw() {
    let rows = "UPDATE users SET verification_requested = true WHERE id = 3;";
    let server = server(rows).await;
    let ask = "POST /premium/verification-request";
    let verified = server.ask(ask, &token(2), "").await;
    let refusal = json!({"detail": "Already verified"});
    assert_eq!((verified.status, read(&verified)), (409, refusal));
    let lapsed = server.ask(ask, &token(3), "").await;
    assert_eq!(lapsed.status, 403);
    let withdrawn = server
        .ask("DELETE /premium/verification-request", &token(3), "")
        .await;
    let asked = &read(&withdrawn)["verification_requested"];
    assert_eq!((withdrawn.status, asked), (200, &json!(false)));
    server.stop().await.remove().await;
}

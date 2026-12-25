/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:21:12.563321
+ Revised: 	2026/12/25 17:25:00.005596
*/

//! What is shown of the badges already held, and what an evaluation leaves of them.

use renar_api_statistics::badges::{Telling, evaluate};
use renar_server::prepare;
use serde_json::{Value, json};

use super::{asked, server};
use crate::running::{Running, settings};

const HELD: &str = "INSERT INTO user_badges
        (id, user_id, badge_code, tier, earned_at, seen_at, showcase_position)
    VALUES (1, 1, 'premiere_night', 1, '2021-01-01Z', now(), 1),
           (2, 1, 'finale', 1, '2021-02-01Z', now(), NULL),
           (3, 1, 'from_later', 1, '2021-03-01Z', now(), NULL);";
const PREMIUM: &str = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 1;";
const LAPSED: &str = "UPDATE users SET premium_until = now() - interval '1 day' WHERE id = 1;";

fn codes(shelf: &Value) -> Vec<&str> {
    let badges = shelf["badges"].as_array().expect("a list");
    badges
        .iter()
        .filter_map(|badge| badge["code"].as_str())
        .collect()
}

#[tokio::test]
async fn the_showcase_leads_only_while_premium_and_unknown_codes_are_left_out() {
    for (premium, expected) in [
        (PREMIUM, ["premiere_night", "finale"]),
        (LAPSED, ["finale", "premiere_night"]),
    ] {
        let server = server(&format!("{HELD}{premium}")).await;
        let mine = asked(&server, ("GET /badges/mine", 1)).await;
        assert_eq!(codes(&mine), expected);
        server.stop().await.remove().await;
    }
}

/// What Upkeep calls: the run ends with its watches, the longest one and the badges stay.
#[tokio::test]
async fn an_evaluation_without_watches_keeps_the_longest_run_and_the_badges() {
    let streak = "INSERT INTO user_streaks (user_id, last_day, run_days, longest)
        VALUES (1, current_date, 3, 9);";
    let server = Running::new(&format!("{HELD}{streak}"), &[]).await;
    let folder = std::env::temp_dir().join(server.schema.name());
    let app = prepare(settings(&server.schema, &folder, &[])).await;
    let app = app.expect("it starts");
    for account in [1, 999] {
        let given = evaluate(&app.database, account, Telling::Nothing).await;
        assert!(given.expect("worked out").is_empty());
    }
    let mine = asked(&server, ("GET /badges/mine", 1)).await;
    assert_eq!(mine["streak"], json!({"current": 0, "longest": 9}));
    assert_eq!(codes(&mine).len(), 2);
    app.database.close().await;
    server.stop().await.remove().await;
}

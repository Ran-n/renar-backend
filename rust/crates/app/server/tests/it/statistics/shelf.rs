/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:21:12.563321
+ Revised: 	2026/12/27 18:04:51.863450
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

/// Title 32 was watched twice in 2020 and title 31 once; 33 has no poster, and the film 34 only a guessed date. Just after
/// midnight in Madrid it is already 2021.
const A_YEAR: &str =
    "INSERT INTO titles (id, media_type, title, poster_url, created_at, updated_at) VALUES
        (31, 'tv_show', 'Larkhollow', 'a.jpg', now(), now()),
        (32, 'tv_show', 'Saltmarsh', 'b.jpg', now(), now()),
        (33, 'tv_show', 'Barefaced', NULL, now(), now()),
        (34, 'film', 'Guesswork', 'd.jpg', now(), now()),
        (35, 'film', 'Matinee', 'e.jpg', now(), now());
    INSERT INTO media_items
            (id, user_id, title_id, status, is_favorite, episodes_watched, created_at, updated_at)
        SELECT id, 1, id, 'watching', false, 0, now(), now() FROM titles WHERE id > 30;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at, utc_offset_minutes)
        VALUES (31, 1, 1, '2020-02-01Z', NULL), (31, 1, 2, '2020-12-31T23:30Z', 60),
               (32, 1, 1, '2020-03-01Z', NULL), (32, 1, 2, '2020-03-02Z', NULL),
               (33, 1, 1, '2020-04-01Z', NULL);
    INSERT INTO watch_events (media_item_id, watched_at, date_origin)
        VALUES (34, '2020-05-01Z', 'assumed'), (35, '2020-05-02Z', 'marked');
    INSERT INTO user_badges (id, user_id, badge_code, tier, earned_at)
        VALUES (1, 1, 'year', 2020, '2021-01-01T12:00Z');";

#[tokio::test]
async fn the_badge_of_a_year_names_what_was_watched_most_in_it() {
    let server = server(A_YEAR).await;
    for call in ["GET /badges/mine", "GET /users/1/badges"] {
        let shelf = asked(&server, (call, 1)).await;
        let year = &shelf["badges"][0];
        assert_eq!((&year["tier"], &year["count"]), (&json!(2020), &json!(12)));
        assert_eq!(year["most_watched"], json!([32, 31, 35]), "{call}");
    }
    server.stop().await.remove().await;
}

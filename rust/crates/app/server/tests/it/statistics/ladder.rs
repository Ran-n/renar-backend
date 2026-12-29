/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.509819
+ Revised: 	2026/12/29 17:07:25.071764
*/

//! The levels as answers tell them, and the last one, which nobody hears of before somebody earns it.

use serde_json::{Value, json};

use super::{asked, server};
use crate::running::Running;

/// Shows of 240 and of 30 episodes, from years ago. Account 1 tapped 100 of the first, one an hour.
const SHOWS: &str = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id IN (1, 3);
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (20, 'tv_show', 'Larkhollow', now(), now()), (21, 'tv_show', 'Saltmarsh', now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT 20, 1, n, date '2001-01-01' + n, now() FROM generate_series(1, 240) AS n UNION ALL
        SELECT 21, 1, n, date '2001-01-01' + n, now() FROM generate_series(1, 30) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, is_favorite, episodes_watched, created_at,
        updated_at) VALUES (20, 1, 20, 'watching', false, 0, now(), now());
    INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
        SELECT 20, 1, n, timestamptz '2021-03-01Z' + n * interval '1 hour', 'marked'
        FROM generate_series(1, 100) AS n;
    INSERT INTO user_badges (id, user_id, badge_code, title_id, tier, earned_at, seen_at)
        VALUES (1, 1, 'on_air', 20, 10, now(), now()), (2, 1, 'on_air', 21, 6, now(), now()),
            (3, 2, 'on_air', 20, 4, now(), now());";
const EARNED: &str =
    "INSERT INTO user_badges (id, user_id, badge_code, title_id, tier, earned_at, seen_at)
    VALUES (9, 1, 'on_air', 20, 11, now(), now());";

async fn tops(server: &Running, (owner, reader): (i32, i32)) -> Vec<Value> {
    let call = format!("GET /users/{owner}/badges");
    let shelf = asked(server, (&call, reader)).await;
    let mut badges = shelf["badges"].as_array().expect("a list").clone();
    badges.sort_by_key(|badge| badge["id"].as_i64());
    badges
        .iter()
        .map(|badge| badge["top_tier"].clone())
        .collect()
}

#[tokio::test]
async fn everybody_may_know_of_ten_levels() {
    let server = server("").await;
    let catalogue = asked(&server, ("GET /badges/catalog", 1)).await;
    for (place, counts, days) in [
        (0, json!([1, 2, 3, 5, 8, 13, 21, 34, 55, 89]), json!([])),
        (
            1,
            json!([2, 3, 5, 8, 13, 21, 34, 55, 89, 144]),
            json!([1, 1, 1, 1, 1, 3, 5, 10, 14, 21]),
        ),
        (2, json!([2, 3, 5, 11, 17, 29, 41, 59, 73, 101]), json!([])),
        (3, json!([2, 3, 5, 7, 11, 13, 19, 29, 37, 43]), json!([])),
        (4, json!([1, 2, 3, 5, 8, 13, 21, 34, 55, 89]), json!([])),
        (5, json!([1, 2, 3, 5, 8, 13, 21, 34, 55, 89]), json!([])),
        (
            6,
            json!([3, 7, 14, 30, 60, 100, 200, 365, 730, 1095]),
            json!([]),
        ),
        (7, json!([12]), json!([])),
    ] {
        let kind = &catalogue[place];
        assert_eq!(
            (&kind["thresholds"], &kind["days"]),
            (&counts, &days),
            "{place}"
        );
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_last_level_shows_once_somebody_has_it() {
    let server = server(SHOWS).await;
    // The show has episodes enough, and nobody is told.
    for reader in [1, 2, 3] {
        assert_eq!(tops(&server, (1, reader)).await, [10, 7], "{reader}");
    }
    assert_eq!(tops(&server, (2, 1)).await, [10]);
    server.schema.run(EARNED).await;
    // Others see it where it was earned, and only its owner everywhere.
    assert_eq!(tops(&server, (1, 3)).await, [11, 7, 11]);
    assert_eq!(tops(&server, (2, 3)).await, [10]);
    assert_eq!(tops(&server, (2, 1)).await, [11]);
    server.stop().await.remove().await;
}

/// Another service says that all of a long show was seen on air, which is never enough for the last level.
const ALL_OF_IT: &str =
    "INSERT INTO titles (id, media_type, title, total_seasons, created_at, updated_at)
        VALUES (22, 'tv_show', 'Farrow', 1, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT 22, 1, n, date '2021-03-01' + n, now() FROM generate_series(1, 150) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, is_favorite, episodes_watched, created_at,
        updated_at) VALUES (22, 1, 22, 'completed', false, 150, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at, date_origin)
        SELECT 22, 1, n, timestamptz '2021-03-01 20:00Z' + n * interval '1 day', 'imported'
        FROM generate_series(1, 150) AS n;
    INSERT INTO user_badges (id, user_id, badge_code, title_id, tier, earned_at, seen_at)
        VALUES (4, 1, 'on_air', 22, 10, now(), now());";

#[tokio::test]
async fn the_tenth_level_is_complete_with_all_of_a_show_that_is_longer() {
    let server = server(&format!("{SHOWS}{ALL_OF_IT}")).await;
    let mut said = Vec::new();
    for change in [
        "SELECT 1",
        // Four seasons that nobody asked the catalogue for yet.
        "UPDATE titles SET total_seasons = 5 WHERE id = 22; DELETE FROM badge_completions",
    ] {
        server.schema.run(change).await;
        let shelf = asked(&server, ("GET /users/1/badges", 2)).await;
        let badges = shelf["badges"].as_array().expect("a list");
        let of = |id: i32| badges.iter().find(|badge| badge["id"] == json!(id));
        let of = |id: i32| of(id).map(|badge| json!([badge["top_tier"], badge["is_complete"]]));
        said.push((of(4), of(1)));
    }
    // The other has 100 of its 240.
    let other = Some(json!([10, false]));
    let expected = [
        (Some(json!([10, true])), other.clone()),
        (Some(json!([10, false])), other),
    ];
    assert_eq!(said, expected);
    server.stop().await.remove().await;
}

async fn next(server: &Running, place: usize) -> Value {
    let progress = asked(server, ("GET /badges/progress", 1)).await;
    let badge = &progress[place];
    json!([badge["count"], badge["next_threshold"], badge["next_days"]])
}

#[tokio::test]
async fn progress_ends_at_the_tenth_level_and_goes_on_for_who_has_the_last() {
    let more = "INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
        SELECT 20, 1, n, timestamptz '2021-03-01Z' + n * interval '1 hour', 'marked'
        FROM generate_series(101, 150) AS n;
        INSERT INTO user_streaks (user_id, last_day, run_days, longest)
            VALUES (1, '2021-03-07', 7, 1100);";
    let server = server(SHOWS).await;
    assert_eq!(next(&server, 1).await, json!([100, 144, 21]));
    server.schema.run(more).await;
    assert_eq!(next(&server, 1).await, json!([150, null, null]));
    assert_eq!(next(&server, 6).await, json!([0, null, null]));
    server.schema.run(EARNED).await;
    assert_eq!(next(&server, 1).await, json!([150, 233, 30]));
    assert_eq!(next(&server, 6).await, json!([0, 1825, null]));
    server.stop().await.remove().await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:04:19.092853
+ Revised: 	2026/12/25 17:55:21.986047
*/

//! The numbers of `/stats`, against what the Python server's functions say of the same rows.

use serde_json::{Value, json};

use super::{asked, read, server, token};

/// A library with every case the statistics tell apart, all of long ago.
const WATCHED: &str = include_str!("watched.sql");

/// What the Python server answers for account 1, but for what depends on the caller's clock.
fn expected() -> Value {
    json!({
        "total_watch_minutes": 686, "film_minutes": 110, "tv_minutes": 576,
        "films_watched": 2, "episodes_watched": 16, "shows_completed": 1, "shows_watching": 2,
        "total_items": 9, "favorites": 2, "books_read": 3, "books_reading": 1,
        "pages_read": 1060, "avg_rating": 67,
        "rating_distribution":
            {"1-10": 1, "61-70": 1, "71-80": 1, "81-90": 1, "91-100": 1},
        "episodes_last_7_days": 0, "episodes_last_30_days": 0, "current_streak_days": 0,
        "most_watched_shows": [
            {"title": "Wholly Seen", "episodes": 10, "minutes": 400, "poster_url": null},
            {"title": "Larkhollow", "episodes": 3, "minutes": 116,
             "poster_url": "/images/titles/4/poster?size=w342"},
            {"title": "As Much As Larkhollow", "episodes": 3, "minutes": 60, "poster_url": null}
        ],
        "by_status": {"completed": 4, "want_to_watch": 2, "watching": 3},
        "by_type": {"film": 3, "tv_show": 4, "book": 2},
        "top_genres": [{"genre": "Comedy", "count": 2}, {"genre": "Drama", "count": 2},
            {"genre": "Adventure", "count": 2}]
    })
}

/// The expected answer with what an offset changes.
fn with_days(longest: i32, (day, weekdays): (&str, Value)) -> Value {
    let mut whole = expected();
    whole["longest_streak_days"] = json!(longest);
    whole["most_active_day"] = json!(day);
    whole["activity_by_weekday"] = weekdays;
    whole
}

#[tokio::test]
async fn the_numbers_are_those_of_the_python_server() {
    let server = server(WATCHED).await;
    let utc = asked(&server, ("GET /stats", 1)).await;
    let weekdays = json!({"Saturday": 1, "Sunday": 2, "Monday": 1});
    assert_eq!(utc, with_days(4, ("Sunday", weekdays)));
    // A watch without a clock of its own takes the caller's.
    let east = asked(&server, ("GET /stats?utc_offset=840", 1)).await;
    let weekdays = json!({"Saturday": 1, "Monday": 1, "Tuesday": 1, "Sunday": 1});
    assert_eq!(east, with_days(3, ("Saturday", weekdays)));
    let nobodys = asked(&server, ("GET /stats", 2)).await;
    assert_eq!(
        (
            &nobodys["total_items"],
            &nobodys["avg_rating"],
            &nobodys["most_active_day"]
        ),
        (&json!(0), &Value::Null, &Value::Null)
    );
    let beyond = server.ask("GET /stats?utc_offset=841", &token(1), "").await;
    let problem = &read(&beyond)["detail"][0];
    let told = [&problem["type"], &problem["loc"][1], &problem["ctx"]["le"]];
    let recorded = [&json!("less_than_equal"), &json!("utc_offset"), &json!(840)];
    assert_eq!((beyond.status, told), (422, recorded));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_recent_watch_counts_and_an_own_poster_shows_while_premium() {
    let recent = "UPDATE episode_watches SET watched_at = now() - interval '1 hour',
            utc_offset_minutes = 0 WHERE episode = 1 AND media_item_id = 4;
        UPDATE episode_watches SET watched_at = now() - interval '25 hours',
            utc_offset_minutes = 0 WHERE episode = 2 AND media_item_id = 4;
        UPDATE episode_watches SET watched_at = now() - interval '20 days',
            utc_offset_minutes = 0 WHERE episode = 3 AND media_item_id = 4;
        UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 1;";
    let server = server(&format!("{WATCHED}{recent}")).await;
    let stats = asked(&server, ("GET /stats", 1)).await;
    let counted = [
        "episodes_last_7_days",
        "episodes_last_30_days",
        "current_streak_days",
    ];
    assert_eq!(
        counted.map(|name| stats[name].as_i64()),
        [Some(2), Some(3), Some(2)]
    );
    let larkhollow = &stats["most_watched_shows"][1];
    assert_eq!(larkhollow["poster_url"], "/images/own-poster");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_ranking_counts_only_confirmed_accounts_that_arent_banned() {
    let premium =
        "UPDATE users SET premium_until = now() + interval '1 day' WHERE id IN (1, 2, 4, 5);";
    let server = server(&format!("{WATCHED}{premium}")).await;
    let places = [(1, 1, 12.5, 686), (2, 8, 100.0, 0), (5, 9, 112.5, 0)];
    for (user, rank, percentile, value) in places {
        let ranking = asked(&server, ("GET /stats/ranking", user)).await;
        let found = [&ranking["rank"], &ranking["total_users"], &ranking["value"]];
        assert_eq!(
            found,
            [&json!(rank), &json!(8), &json!(value)],
            "account {user}"
        );
        assert_eq!(ranking["percentile"], json!(percentile));
    }
    // A banned account is refused as anywhere else.
    let banned = server.ask("GET /stats/ranking", &token(4), "").await;
    assert_eq!(banned.status, 403);
    let lapsed = server.ask("GET /stats/ranking", &token(3), "").await;
    assert_eq!(lapsed.status, 403);
    server.stop().await.remove().await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:43:54.789050
+ Revised: 	2026/12/25 17:43:54.789050
*/

//! What may not be marked or asked, and which day of the diary a watch falls on.

use serde_json::json;

use super::{TITLES, read, token};
use crate::around::nobody;
use crate::running::Running;

const SERIES: &str = r#"{"media_type": "tv_show", "title_id": 1}"#;

#[tokio::test]
async fn an_episode_not_shown_yet_is_refused_and_one_without_a_day_is_not() {
    let undated = "INSERT INTO episodes (title_id, season, episode_number, updated_at)
        VALUES (1, 1, 4, now());";
    let server = Running::beside(nobody(), &format!("{TITLES}{undated}")).await;
    let added = server.ask("POST /media", &token(1), SERIES).await;
    assert_eq!(added.status, 201);
    let reason = json!("S01E03 has not aired yet (air date: 2900-01-01)");
    for (call, body) in [
        ("PUT /media/1/episodes/1/3", "{}"),
        (
            "POST /media/1/episodes/bulk",
            r#"{"season": 1, "episodes": [1, 3]}"#,
        ),
    ] {
        let refused = server.ask(call, &token(1), body).await;
        let detail = read(&refused.body)["detail"].clone();
        assert_eq!((refused.status, detail), (422, reason.clone()), "{call}");
    }
    let marked = server
        .ask("PUT /media/1/episodes/1/4", &token(1), "{}")
        .await;
    assert_eq!(marked.status, 200);
    let schema = server.stop().await;
    let kept = "SELECT episode::text FROM episode_watches";
    assert_eq!(schema.lines(kept).await, ["4"]);
    schema.remove().await;
}

#[tokio::test]
async fn the_times_watched_come_in_pages_of_a_bounded_size() {
    let server = Running::beside(nobody(), TITLES).await;
    let added = server.ask("POST /media", &token(1), SERIES).await;
    assert_eq!(added.status, 201);
    for (query, status) in [
        ("limit=0", 422),
        ("limit=201", 422),
        ("limit=200", 200),
        ("offset=-1", 422),
    ] {
        let call = format!("GET /media/1/rewatch-events?{query}");
        let answer = server.ask(&call, &token(1), "").await;
        assert_eq!(answer.status, status, "{query}");
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_watch_falls_on_the_day_of_its_own_clock_or_else_the_readers() {
    let server = Running::beside(nobody(), TITLES).await;
    let added = server.ask("POST /media", &token(1), SERIES).await;
    assert_eq!(added.status, 201);
    let both = r#"{"season": 1, "episodes": [1, 2]}"#;
    let marked = server
        .ask("POST /media/1/episodes/bulk", &token(1), both)
        .await;
    assert_eq!(marked.status, 200);
    for table in ["episode_watches", "watch_events"] {
        server
            .schema
            .run(&format!(
                "UPDATE {table} SET watched_at = '2026-05-11 04:00Z', utc_offset_minutes = -300
                    WHERE episode = 1;
                UPDATE {table} SET watched_at = '2026-05-10 22:30Z', utc_offset_minutes = NULL
                    WHERE episode = 2;"
            ))
            .await;
    }
    for (query, episodes) in [
        ("from=2026-05-10&to=2026-05-10", vec![1, 2]),
        ("from=2026-05-10&to=2026-05-10&utc_offset=120", vec![1]),
        ("from=2026-05-11&to=2026-05-11&utc_offset=120", vec![2]),
    ] {
        let call = format!("GET /diary?{query}");
        let rows = read(&server.ask(&call, &token(1), "").await.body);
        let rows = rows.as_array().expect("a list of watches");
        let mut shown: Vec<i64> = rows
            .iter()
            .filter_map(|row| row["episode"].as_i64())
            .collect();
        shown.sort_unstable();
        assert_eq!(shown, episodes, "{query}");
    }
    server.stop().await.remove().await;
}

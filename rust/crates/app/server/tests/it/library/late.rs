/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.396066
+ Revised: 	2026/12/27 21:49:22.360415
*/

//! A series whose catalogue takes longer for its seasons than whoever finished it waits.

use std::time::{Duration, Instant};

use renar_fake_service::{Canned, FakeService, Received};
use renar_test_database::TestSchema;
use serde_json::{Value, json};

use super::{TITLES, read, token};
use crate::around::catalogues;
use crate::running::Running;

const FINISHED: &str = r#"{"media_type": "tv_show", "title_id": 1, "status": "completed"}"#;
/// Longer than an answer waits.
const SLOW: Duration = Duration::from_secs(8);
const MARKED: &str = "SELECT season || 'x' || episode || ' ' || date_origin
    FROM watch_events ORDER BY season, episode";
const WAITING: &str = "SELECT media_item_id::text FROM late_seasons";
const NOBODY: [&str; 0] = [];

fn season(number: i32) -> Value {
    let episode = |episode| json!({"episode_number": episode, "name": "E", "air_date": "2020-01-01", "runtime": 40});
    let mut episodes = vec![episode(1), episode(2)];
    // One that wasn't shown is never marked.
    episodes.push(json!({"episode_number": 3, "name": "E", "air_date": "2900-01-01"}));
    json!({ "season_number": number, "episodes": episodes })
}

/// A catalogue whose second season comes slowly.
async fn catalogue() -> FakeService {
    let answer = |asked: &Received| match asked.path.as_str() {
        "/tv/5/season/1" => Canned::json(200, &season(1)),
        "/tv/5/season/2" => Canned::json(200, &season(2)).after(SLOW),
        _ => Canned::json(404, &json!({})),
    };
    FakeService::start(answer).await.expect("a port")
}

async fn server(films: &FakeService, more: &str) -> Running {
    let first = format!("{TITLES}UPDATE titles SET total_seasons = 2 WHERE id = 1;{more}");
    let outside = catalogues((films.address(), films.address()));
    Running::beside(outside, &first).await
}

/// Waits until a query gives this.
async fn until(schema: &TestSchema, query: &str, expected: &[&str]) {
    let mut found = Vec::new();
    for _ in 0..600 {
        found = schema.lines(query).await;
        if found == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{found:?} is not {expected:?}");
}

#[tokio::test]
async fn whoever_finishes_it_waits_seconds_and_the_rest_is_marked_afterwards() {
    let films = catalogue().await;
    let server = server(&films, "").await;
    let start = Instant::now();
    let added = server.ask("POST /media", &token(1), FINISHED).await;
    assert_eq!(added.status, 201);
    assert!(start.elapsed() < SLOW, "it waited {:?}", start.elapsed());
    assert_eq!(read(&added.body)["episodes_watched"], 2);
    let all = ["1x1 bulk", "1x2 bulk", "2x1 bulk", "2x2 bulk"];
    until(&server.schema, MARKED, &all).await;
    until(&server.schema, WAITING, &NOBODY).await;
    let entry = server.ask("GET /media/1", &token(1), "").await;
    assert_eq!(read(&entry.body)["episodes_watched"], 4);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn who_changes_their_mind_meanwhile_gets_nothing_marked() {
    let films = catalogue().await;
    let server = server(&films, "").await;
    let added = server.ask("POST /media", &token(1), FINISHED).await;
    assert_eq!(added.status, 201);
    assert_eq!(server.schema.lines(WAITING).await, ["1"]);
    let back = r#"{"status": "watching"}"#;
    let back = server.ask("PATCH /media/1", &token(1), back).await;
    assert_eq!(back.status, 200);
    assert_eq!(server.schema.lines(WAITING).await, NOBODY);
    let stored = "SELECT count(*)::text FROM episodes WHERE season = 2";
    until(&server.schema, stored, &["3"]).await;
    server.settled().await;
    let schema = server.stop().await;
    let late = "SELECT count(*)::text FROM episode_watches WHERE season = 2";
    assert_eq!(schema.lines(late).await, ["0"]);
    schema.remove().await;
}

/// What a server left when it was stopped is done by the next one.
#[tokio::test]
async fn a_server_started_again_marks_what_the_last_one_left() {
    let left =
        "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (1, 1, 1, 'completed', 0, false, now(), now());
        INSERT INTO late_seasons (media_item_id, after_episode, watched_at, utc_offset_minutes)
            SELECT 1, max(id), '2026-02-03 10:00Z', 60 FROM episodes;";
    let films = catalogue().await;
    let server = server(&films, left).await;
    let marked =
        "SELECT season || 'x' || episode || ' ' || watched_at::date || ' ' || utc_offset_minutes
        FROM watch_events WHERE season = 2 ORDER BY episode";
    let all = ["2x1 2026-02-03 60", "2x2 2026-02-03 60"];
    until(&server.schema, marked, &all).await;
    until(&server.schema, WAITING, &NOBODY).await;
    server.stop().await.remove().await;
}

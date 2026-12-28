/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.396066
+ Revised: 	2026/12/28 12:14:50.096465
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
        INSERT INTO late_seasons (media_item_id, watched_at, utc_offset_minutes)
            VALUES (1, '2026-02-03 10:00Z', 60);";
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

const DUE: &str = "SELECT count(*)::text FROM late_seasons WHERE next_try <= now()";

/// What the owner says of an episode stands, however often its series is tried again.
#[tokio::test]
async fn a_mark_taken_off_never_comes_back() {
    let films = FakeService::start(|asked: &Received| match asked.path.as_str() {
        "/tv/5/season/1" => Canned::json(200, &season(1)),
        _ => Canned::json(500, &json!({})),
    });
    let films = films.await.expect("a port");
    let server = server(&films, "").await;
    let added = server.ask("POST /media", &token(1), FINISHED).await;
    assert_eq!(added.status, 201);
    server.settled().await;
    until(&server.schema, DUE, &["0"]).await;
    let off = r#"{"watched": false}"#;
    let off = server
        .ask("PUT /media/1/episodes/1/1", &token(1), off)
        .await;
    assert_eq!(off.status, 200);
    let due = "UPDATE late_seasons SET next_try = now()";
    server.schema.run(due).await;
    // Somebody else's series has everything looked at that is due.
    let other = server.ask("POST /media", &token(2), FINISHED).await;
    assert_eq!(other.status, 201);
    until(&server.schema, DUE, &["0"]).await;
    server.settled().await;
    let marked = "SELECT season || 'x' || episode FROM episode_watches WHERE media_item_id = 1";
    assert_eq!(server.schema.lines(marked).await, ["1x2"]);
    assert_eq!(server.schema.lines(WAITING).await, ["2"]);
    server.stop().await.remove().await;
}

/// The details of a series, which come slowly, and then its seasons.
async fn slow() -> FakeService {
    let details = json!({"id": 5, "name": "Larkhollow", "number_of_seasons": 2});
    let answer = move |asked: &Received| match asked.path.as_str() {
        "/tv/5" => Canned::json(200, &details).after(SLOW),
        "/tv/5/season/1" => Canned::json(200, &season(1)),
        "/tv/5/season/2" => Canned::json(200, &season(2)),
        _ => Canned::json(200, &json!({})),
    };
    FakeService::start(answer).await.expect("a port")
}

/// It was added while its catalogue was away, so nobody knows how many seasons it has.
#[tokio::test]
async fn a_series_of_unknown_length_is_asked_for_before_it_is_marked_whole() {
    let films = slow().await;
    let outside = catalogues((films.address(), films.address()));
    let server = Running::beside(outside, TITLES).await;
    let start = Instant::now();
    let added = server.ask("POST /media", &token(1), FINISHED).await;
    assert_eq!(added.status, 201);
    assert!(start.elapsed() < SLOW, "{:?}", start.elapsed());
    let all = ["1x1 bulk", "1x2 bulk", "2x1 bulk", "2x2 bulk"];
    until(&server.schema, MARKED, &all).await;
    until(&server.schema, WAITING, &NOBODY).await;
    server.stop().await.remove().await;
}

/// It goes by the episodes that are known once it has waited enough. The rest is there for the next one.
#[tokio::test]
async fn nothing_else_waits_for_a_slow_season() {
    let followed = "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched,
            is_favorite, created_at, updated_at)
        VALUES (1, 1, 1, 'watching', 0, false, now(), now());";
    for (call, body) in [
        ("PUT /media/1/episodes/2/1", "{}"),
        ("GET /upcoming/history", ""),
    ] {
        let films = catalogue().await;
        let server = server(&films, followed).await;
        let start = Instant::now();
        assert_eq!(
            server.ask(call, &token(1), body).await.status,
            200,
            "{call}"
        );
        assert!(start.elapsed() < SLOW, "{call}: {:?}", start.elapsed());
        let stored = "SELECT count(*)::text FROM episodes WHERE season = 2";
        until(&server.schema, stored, &["3"]).await;
        server.stop().await.remove().await;
    }
}

/// `TheTVDB` numbers the series in one season of four, and its own catalogue in two of two.
const LENT: &str = "INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (1, 1, 4, '2020-01-01', now());
    INSERT INTO borrowed_episodes (title_id) VALUES (1);";

/// Marks in both ways of numbering would stay for good, so none is made until its own list is there.
#[tokio::test]
async fn a_series_with_lent_episodes_is_marked_once_its_own_are_there() {
    let films = catalogue().await;
    let server = server(&films, LENT).await;
    let added = server.ask("POST /media", &token(1), FINISHED).await;
    let entry = read(&added.body);
    let told = ["status", "episodes_watched", "episodes_left"].map(|field| entry[field].clone());
    assert_eq!(told, [json!("completed"), json!(0), json!(0)], "{entry}");
    assert_eq!(server.schema.lines(MARKED).await, NOBODY);
    let all = ["1x1 bulk", "1x2 bulk", "2x1 bulk", "2x2 bulk"];
    until(&server.schema, MARKED, &all).await;
    until(&server.schema, WAITING, &NOBODY).await;
    let entry = server.ask("GET /media/1", &token(1), "").await;
    let entry = read(&entry.body);
    assert_eq!(
        (&entry["status"], &entry["episodes_left"]),
        (&json!("completed"), &json!(0))
    );
    server.stop().await.remove().await;
}

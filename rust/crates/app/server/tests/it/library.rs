/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.566161
+ Revised: 	2026/12/29 17:07:24.674463
*/

//! The library in the cases the recorded contract can't show: at the same moment, someone else's
//! things, and with the catalogue away.

mod away;
mod counts;
mod days;
mod graded;
mod languages;
mod late;
mod leaked;
mod others;
mod rules;
mod twice;

use chrono::Utc;
use renar_model_auth::access_token;
use serde_json::{Value, json};

use crate::around::nobody;
use crate::running::{KEY, Running};

/// A series the catalogue knows, with two episodes that were shown and one that wasn't.
pub(super) const TITLES: &str =
    "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
    VALUES (1, 'tv_show', 5, 'Larkhollow', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    VALUES (1, 1, 1, '2020-01-01', now()), (1, 1, 2, '2020-01-08', now()),
        (1, 1, 3, '2900-01-01', now());";
pub(super) const FILM: &str =
    r#"{"media_type": "film", "title": "The Amber Tide", "status": "completed"}"#;

pub(super) fn token(user: i32) -> String {
    access_token(user, KEY, (Utc::now(), 5))
}

pub(super) fn read(body: &[u8]) -> Value {
    serde_json::from_slice(body).expect("JSON")
}

#[tokio::test]
async fn two_quick_taps_add_one_entry() {
    let server = Running::beside(nobody(), TITLES).await;
    let token = token(1);
    let (one, other) = tokio::join!(
        server.ask("POST /media", &token, FILM),
        server.ask("POST /media", &token, FILM),
    );
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409]);
    let schema = server.stop().await;
    let kept =
        "SELECT (SELECT count(*) FROM media_items) || ' ' || (SELECT count(*) FROM watch_events)
        || ' ' || (SELECT count(*) FROM titles WHERE media_type = 'film')";
    assert_eq!(schema.lines(kept).await, ["1 1 1"]);
    schema.remove().await;
}

#[tokio::test]
async fn an_entry_is_for_its_owner_only() {
    let server = Running::beside(nobody(), TITLES).await;
    let added = server.ask("POST /media", &token(1), FILM).await;
    let path = format!("GET /media/{}", read(&added.body)["id"]);
    let mine = server.ask(&path, &token(1), "").await;
    assert_eq!((mine.status, mine.body), (200, added.body));
    let theirs = server.ask(&path, &token(2), "").await;
    let refusal = json!({"detail": "Not found"});
    assert_eq!((theirs.status, read(&theirs.body)), (404, refusal));
    for id in [i64::from(i32::MAX) + 1, i64::MIN] {
        let none = server.ask(&format!("GET /media/{id}"), &token(1), "").await;
        assert_eq!(none.status, 422, "{id}");
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_finished_series_is_marked_from_what_is_known_when_the_catalogue_is_away() {
    let server = Running::beside(nobody(), TITLES).await;
    let body = r#"{"media_type": "tv_show", "title_id": 1, "status": "completed", "rating": 80}"#;
    let added = server.ask("POST /media", &token(1), body).await;
    let entry = read(&added.body);
    assert_eq!(
        (added.status, &entry["episodes_watched"]),
        (201, &json!(2)),
        "{entry}"
    );
    assert_eq!(entry["rating"], 80);
    let schema = server.stop().await;
    let marked = "SELECT season || 'x' || episode FROM episode_watches ORDER BY episode";
    assert_eq!(schema.lines(marked).await, ["1x1", "1x2"]);
    schema.remove().await;
}

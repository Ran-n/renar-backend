/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:10:52.883654
+ Revised: 	2026/12/25 17:10:52.883654
*/

//! Someone else's entries and lists are as if they weren't there.

use super::{TITLES, token};
use crate::around::nobody;
use crate::running::Running;

const ENTRY: &str = r#"{"media_type": "tv_show", "title_id": 1, "status": "watching"}"#;
const DATES: [(&str, &str); 2] = [
    (
        "PATCH /media/1/watch-date",
        r#"{"season": 1, "episode": 1, "watched_at": "2021-01-01T00:00:00Z"}"#,
    ),
    (
        "PATCH /media/1/rewatch-events/1/date",
        r#"{"watched_at": "2021-01-01T00:00:00Z"}"#,
    ),
];

/// Every route that names an entry of user 1, asked by user 2.
const OF_AN_ENTRY: [(&str, &str); 19] = [
    ("GET /media/1", ""),
    ("PATCH /media/1", r#"{"notes": "mine now"}"#),
    ("DELETE /media/1", ""),
    ("DELETE /media/1/poster", ""),
    ("DELETE /media/1/backdrop", ""),
    ("GET /media/1/status-history", ""),
    ("GET /media/1/episodes", ""),
    ("PUT /media/1/episodes/1/1", r#"{"rating": 1}"#),
    (
        "POST /media/1/episodes/bulk",
        r#"{"season": 1, "episodes": [1]}"#,
    ),
    ("DELETE /media/1/episodes/1/1/still", ""),
    ("PUT /media/1/seasons/1/rating", r#"{"rating": 1}"#),
    ("DELETE /media/1/seasons/1/rating", ""),
    ("POST /media/1/rewatch", "{}"),
    ("DELETE /media/1/rewatch", "{}"),
    ("GET /media/1/rewatch-events", ""),
    ("DELETE /media/1/rewatch-events/1", ""),
    ("PATCH /media/1/rewatch-events/1", r#"{"rating": 1}"#),
    ("PUT /media/1/watch-place", r#"{"season": 1, "episode": 1}"#),
    ("PUT /media/1/rewatch-events/1/place", "{}"),
];

#[tokio::test]
async fn an_entry_of_someone_else_is_not_found_by_any_route() {
    let server = Running::beside(nobody(), TITLES).await;
    let added = server.ask("POST /media", &token(1), ENTRY).await;
    assert_eq!(added.status, 201);
    let marked = server
        .ask("PUT /media/1/episodes/1/1", &token(1), "{}")
        .await;
    assert_eq!(marked.status, 200);
    for (call, body) in OF_AN_ENTRY.into_iter().chain(DATES) {
        let answer = server.ask(call, &token(2), body).await;
        assert_eq!(answer.status, 404, "{call}");
    }
    let title = server.ask("GET /media/by-title/1", &token(2), "").await;
    assert_eq!(title.status, 404);
    let diary = server.ask("GET /diary", &token(2), "").await;
    assert_eq!(diary.body, b"[]");
    let schema = server.stop().await;
    let kept = "SELECT coalesce(notes, '-') || ' ' || (SELECT count(*) FROM episode_watches)
        || ' ' || (SELECT count(*) FROM watch_events) FROM media_items";
    assert_eq!(schema.lines(kept).await, ["- 1 1"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_list_of_someone_else_is_not_found_by_any_route() {
    let server = Running::beside(nobody(), TITLES).await;
    let made = server
        .ask("POST /lists", &token(1), r#"{"name": "Mine"}"#)
        .await;
    assert_eq!(made.status, 201);
    let item = r#"{"media_type": "tv_show", "title_id": 1}"#;
    let added = server.ask("POST /lists/1/items", &token(1), item).await;
    assert_eq!(added.status, 201);
    for (call, body) in [
        ("GET /lists/1", ""),
        ("PATCH /lists/1", r#"{"name": "Theirs"}"#),
        ("DELETE /lists/1", ""),
        ("POST /lists/1/items", item),
        ("DELETE /lists/1/items/1", ""),
        ("PUT /lists/1/items/reorder", r#"{"item_ids": [1]}"#),
    ] {
        let answer = server.ask(call, &token(2), body).await;
        assert_eq!(answer.status, 404, "{call}");
    }
    let theirs = server.ask("GET /lists", &token(2), "").await;
    assert_eq!(theirs.body, b"[]");
    let schema = server.stop().await;
    let kept = "SELECT name || ' ' || (SELECT count(*) FROM list_items) FROM lists";
    assert_eq!(schema.lines(kept).await, ["Mine 1"]);
    schema.remove().await;
}

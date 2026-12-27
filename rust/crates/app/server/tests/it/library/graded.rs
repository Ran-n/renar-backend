/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.337024
+ Revised: 	2026/12/27 21:49:22.328361
*/

//! A film that was graded before it was watched: the grade is no watch until its owner says so.

use serde_json::json;

use super::{TITLES, read, token};
use crate::around::nobody;
use crate::running::Running;

const EVENTS: &str = "SELECT concat_ws(' ', date_origin, rating, is_initial,
        watched_at > now() - interval '1 minute', utc_offset_minutes)
    FROM watch_events ORDER BY id";

/// A planned film with a grade from ten days ago.
async fn planned() -> Running {
    let server = Running::beside(nobody(), TITLES).await;
    let film = r#"{"media_type": "film", "title": "The Amber Tide", "status": "want_to_watch"}"#;
    let added = server.ask("POST /media", &token(1), film).await;
    assert_eq!(added.status, 201);
    let grade = r#"{"rating": 80}"#;
    let graded = server.ask("PATCH /media/1", &token(1), grade).await;
    assert_eq!(graded.status, 200);
    let long_ago = "UPDATE watch_events SET watched_at = now() - interval '10 days'";
    server.schema.run(long_ago).await;
    assert_eq!(server.schema.lines(EVENTS).await, ["80 t f"]);
    server
}

async fn becomes(server: &Running, status: &str) {
    let change = json!({ "status": status }).to_string();
    let changed = server.ask("PATCH /media/1", &token(1), &change).await;
    assert_eq!(changed.status, 200);
    assert_eq!(read(&changed.body)["rating"], 80);
}

#[tokio::test]
async fn watching_a_graded_film_is_its_first_watch_and_keeps_the_grade() {
    for status in ["watching", "completed"] {
        let server = planned().await;
        becomes(&server, status).await;
        assert_eq!(
            server.schema.lines(EVENTS).await,
            ["marked 80 t t"],
            "{status}"
        );
        server.stop().await.remove().await;
    }
}

#[tokio::test]
async fn a_watch_that_says_where_its_date_is_from_stays_as_it_was() {
    let server = planned().await;
    let imported = "UPDATE watch_events SET date_origin = 'imported'";
    server.schema.run(imported).await;
    becomes(&server, "completed").await;
    assert_eq!(server.schema.lines(EVENTS).await, ["imported 80 t f"]);
    server.stop().await.remove().await;
}

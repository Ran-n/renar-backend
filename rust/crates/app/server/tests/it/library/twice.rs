/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:10:52.918366
+ Revised: 	2026/12/25 17:10:52.918366
*/

//! Two requests at the same moment.

use super::{FILM, TITLES, token};
use crate::around::nobody;
use crate::running::Running;

/// The statuses of the same request sent twice at once, in order.
async fn both(server: &Running, call: &str, body: &str) -> [u16; 2] {
    let token = token(1);
    let (one, other) = tokio::join!(
        server.ask(call, &token, body),
        server.ask(call, &token, body),
    );
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    statuses
}

#[tokio::test]
async fn an_episode_marked_twice_is_marked_once_and_graded_once() {
    let server = Running::beside(nobody(), TITLES).await;
    let entry = r#"{"media_type": "tv_show", "title_id": 1}"#;
    assert_eq!(
        server.ask("POST /media", &token(1), entry).await.status,
        201
    );
    let call = "PUT /media/1/episodes/1/1";
    assert_eq!(both(&server, call, r#"{"rating": 70}"#).await, [200, 200]);
    let season = "PUT /media/1/episodes/1/2";
    assert_eq!(both(&server, season, "{}").await, [200, 200]);
    let graded = "PUT /media/1/seasons/1/rating";
    assert_eq!(both(&server, graded, r#"{"rating": 90}"#).await, [200, 200]);
    let rewatch = r#"{"season": 1, "episode": 1}"#;
    let again = server
        .ask("POST /media/1/rewatch", &token(1), rewatch)
        .await;
    assert_eq!(again.status, 200);
    let undo = both(&server, "DELETE /media/1/rewatch", rewatch).await;
    assert_eq!(undo, [200, 404]);
    let schema = server.stop().await;
    let kept = "SELECT (SELECT count(*) FROM episode_watches) || ' '
        || (SELECT count(*) FROM watch_events) || ' ' || (SELECT count(*) FROM season_ratings)
        || ' ' || episodes_watched FROM media_items";
    assert_eq!(schema.lines(kept).await, ["2 2 1 2"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_title_goes_into_a_list_once_and_an_entry_is_deleted_once() {
    let server = Running::beside(nobody(), TITLES).await;
    let made = server
        .ask("POST /lists", &token(1), r#"{"name": "Later"}"#)
        .await;
    assert_eq!(made.status, 201);
    let item = r#"{"media_type": "film", "title": "The Amber Tide"}"#;
    assert_eq!(both(&server, "POST /lists/1/items", item).await, [201, 409]);
    assert_eq!(server.ask("POST /media", &token(1), FILM).await.status, 201);
    assert_eq!(both(&server, "DELETE /media/1", "").await, [204, 404]);
    let schema = server.stop().await;
    let kept =
        "SELECT (SELECT count(*) FROM list_items) || ' ' || (SELECT count(*) FROM media_items)
        || ' ' || (SELECT count(*) FROM watch_events)";
    assert_eq!(schema.lines(kept).await, ["1 0 0"]);
    schema.remove().await;
}

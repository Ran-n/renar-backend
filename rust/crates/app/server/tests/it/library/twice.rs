/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:10:52.918366
+ Revised: 	2026/12/28 09:24:50.737646
*/

//! Two requests at the same moment.

use super::{FILM, TITLES, token};
use crate::around::nobody;
use crate::held::until_one_waits_for;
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

#[tokio::test]
async fn a_list_and_a_time_watched_are_deleted_once() {
    let server = Running::beside(nobody(), TITLES).await;
    let made = server
        .ask("POST /lists", &token(1), r#"{"name": "Later"}"#)
        .await;
    assert_eq!(made.status, 201);
    assert_eq!(both(&server, "DELETE /lists/1", "").await, [204, 404]);
    assert_eq!(server.ask("POST /media", &token(1), FILM).await.status, 201);
    let again = server.ask("POST /media/1/rewatch", &token(1), "{}").await;
    assert_eq!(again.status, 200);
    let remove = "DELETE /media/1/rewatch-events/2";
    assert_eq!(both(&server, remove, "").await, [200, 404]);
    let schema = server.stop().await;
    let kept = "SELECT count(*) || ' ' || bool_and(is_initial) FROM watch_events";
    assert_eq!(schema.lines(kept).await, ["1 true"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_relink_beside_an_add_of_the_same_title_leaves_one_entry_with_it() {
    let picked = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
        VALUES (9, 'film', 9, 'Salt Roads', now(), now());";
    let server = Running::beside(nobody(), &format!("{TITLES}{picked}")).await;
    assert_eq!(server.ask("POST /media", &token(1), FILM).await.status, 201);
    let token = token(1);
    let (relinked, added) = tokio::join!(
        server.ask("PATCH /media/1", &token, r#"{"title_id": 9}"#),
        server.ask(
            "POST /media",
            &token,
            r#"{"media_type": "film", "title_id": 9}"#
        ),
    );
    let statuses = (relinked.status, added.status);
    assert!(matches!(statuses, (200, 409) | (409, 201)), "{statuses:?}");
    let schema = server.stop().await;
    let kept = "SELECT count(*)::text FROM media_items WHERE title_id = 9";
    assert_eq!(schema.lines(kept).await, ["1"]);
    schema.remove().await;
}

/// Whoever holds the account takes titles next, as a suspension and a relink do. Adding held the title first, and one of
/// the two was ended.
#[tokio::test]
async fn an_add_waits_for_the_account_before_it_holds_the_title() {
    let server = Running::beside(nobody(), TITLES).await;
    let token = token(1);
    // The session was just used, so the next request doesn't write that down.
    assert_eq!(server.ask("GET /auth/me", &token, "").await.status, 200);
    let hold = "BEGIN; SELECT FROM users WHERE id = 1 FOR NO KEY UPDATE";
    let mut other = server.schema.stay(hold).await;
    let go_on = async {
        until_one_waits_for(&server.schema, "'users'::regclass").await;
        let titles = "SET LOCAL lock_timeout = '5s'; SELECT FROM titles FOR NO KEY UPDATE; COMMIT";
        other.tries(titles).await
    };
    let (added, went_on) = tokio::join!(server.ask("POST /media", &token, FILM), go_on);
    assert!(went_on, "the title was held already");
    assert_eq!(added.status, 201);
    server.stop().await.remove().await;
}

/// An entry moves from title 5 to title 9 beside what a suspension does: it holds the account and then
/// the titles it graded, by number.
#[tokio::test]
async fn a_relink_waits_for_who_holds_the_account_or_its_titles() {
    let linked = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
        VALUES (5, 'film', NULL, 'Salt Road', now(), now()), (9, 'film', 9, 'Salt Roads', now(), now());
        INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, rating,
            created_at, updated_at) VALUES (1, 1, 5, 'completed', 0, false, 80, now(), now());";
    for (first, table) in [
        ("SELECT FROM users WHERE id = 1", "'users'::regclass"),
        ("SELECT FROM titles WHERE id = 5", "'titles'::regclass"),
    ] {
        let server = Running::beside(nobody(), linked).await;
        let token = token(1);
        // The session was just used, so the next request doesn't write that down.
        assert_eq!(server.ask("GET /auth/me", &token, "").await.status, 200);
        let hold = format!("BEGIN; {first} FOR NO KEY UPDATE");
        let mut other = server.schema.stay(&hold).await;
        let go_on = async {
            until_one_waits_for(&server.schema, table).await;
            let next = "SELECT FROM titles WHERE id = 9 FOR NO KEY UPDATE; COMMIT";
            other.tries(next).await
        };
        let relink = server.ask("PATCH /media/1", &token, r#"{"title_id": 9}"#);
        let (relinked, went_on) = tokio::join!(relink, go_on);
        assert!(went_on, "{first}");
        assert_eq!(relinked.status, 200, "{first}");
        let schema = server.stop().await;
        let grades = "SELECT concat_ws(' ', id, rating_sum, rating_count) FROM titles ORDER BY id";
        assert_eq!(schema.lines(grades).await, ["5 0 0", "9 80 1"]);
        schema.remove().await;
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.266385
+ Revised: 	2026/12/28 04:21:26.266385
*/

//! What an import takes for the whole of a series, and the dates of its watches.

use renar_fake_service::{Canned, FakeService, Received};
use serde_json::{Value, json};

use super::tv_time::{answer, beside, beside_both, episodes, films, series, tv_time, tvdb_answer};
use super::{PLAIN, import, renar, server};

/// Two episodes that were shown, a special, one still to come and one without a day.
fn with_more_to_come(asked: &Received) -> Canned {
    if asked.path != "/series/200/episodes/default" {
        return tvdb_answer(asked);
    }
    Canned::json(
        200,
        &json!({"data": {"episodes": [
            {"seasonNumber": 0, "number": 1, "name": "Before", "aired": "1998-01-01"},
            {"seasonNumber": 1, "number": 1, "name": "One", "aired": "1999-01-01"},
            {"seasonNumber": 1, "number": 2, "name": "Two", "aired": "1999-01-08"},
            {"seasonNumber": 1, "number": 3, "name": "Three", "aired": "2900-01-01"},
            {"seasonNumber": 1, "number": 4, "name": "Four"}]}}),
    )
}

/// Whoever saw all there was to see is through with it, whatever is announced.
#[tokio::test]
async fn specials_and_what_is_to_come_arent_missing_from_a_series() {
    let film_catalogue = FakeService::start(answer).await.expect("a service");
    let tvdb = FakeService::start(with_more_to_come).await;
    let tvdb = tvdb.expect("a service");
    let server = beside_both((&film_catalogue, &tvdb), "").await;
    let file = tv_time(&[
        series(&["200,Only there,0"]),
        episodes(&["200,1,1,2020-01-01 10:00:00", "200,1,2,2020-01-02 10:00:00"]),
    ]);
    import(&server, PLAIN, &file).await;
    let schema = server.stop().await;
    let entry = "SELECT concat_ws(' ', total_episodes, status, episodes_watched)
        FROM media_items JOIN titles ON titles.id = title_id";
    assert_eq!(schema.lines(entry).await, ["2 completed 2"]);
    schema.remove().await;
}

const DATES: &str = "SELECT count(*) FILTER (WHERE at > now() + interval '5 minutes') || ' of '
        || count(*) FROM (
    SELECT watched_at AS at FROM episode_watches UNION ALL SELECT watched_at FROM watch_events
    UNION ALL SELECT last_watched_at FROM media_items
    UNION ALL SELECT changed_at FROM status_changes) AS dates";

/// A watch of a day to come would stay on top of the home screen until then.
#[tokio::test]
async fn nothing_in_a_file_of_renars_was_watched_in_the_future() {
    let server = server("DELETE FROM media_items;").await;
    let ahead = "2900-01-01T00:00:00Z";
    let row: Value = json!({"source": "series", "ref": null, "title": "Dark", "status": "watching",
        "episode_watches": [{"season": 1, "episode": 1, "watched_at": ahead}],
        "watch_events": [{"season": 1, "episode": 1, "watched_at": ahead},
            {"season": 1, "episode": 1, "watched_at": "2020-01-01T00:00:00Z"}],
        "status_history": [{"status": "watching", "changed_at": ahead}]});
    let done = import(&server, PLAIN, &renar(&json!({"library": [row]}))).await;
    assert_eq!(done["episodes"], json!(1), "{done}");
    let schema = server.stop().await;
    assert_eq!(schema.lines(DATES).await, ["0 of 4"]);
    schema.remove().await;
}

#[tokio::test]
async fn nothing_in_a_file_of_tv_times_was_watched_in_the_future() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "DELETE FROM media_items;").await;
    let file = tv_time(&[
        series(&["100,Dark,0"]),
        episodes(&["100,1,1,2900-01-01 10:00:00"]),
        films(&["Heat,watch,,1995-01-01,2900-01-01 10:00:00,a"]),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["movies"], json!(1), "{done}");
    let schema = server.stop().await;
    let ahead = schema.lines(DATES).await;
    assert!(ahead[0].starts_with("0 of "), "{ahead:?}");
    let assumed = "SELECT DISTINCT date_origin::text FROM (SELECT date_origin FROM episode_watches
        UNION ALL SELECT date_origin FROM watch_events) AS dates";
    assert_eq!(schema.lines(assumed).await, ["assumed"]);
    schema.remove().await;
}

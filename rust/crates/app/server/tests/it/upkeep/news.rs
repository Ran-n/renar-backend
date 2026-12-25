/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.473940
+ Revised: 	2026/12/25 18:50:36.193128
*/

//! New episodes, and what the catalogue changed.

use chrono::{TimeDelta, Utc};
use serde_json::{Value, json};

use super::bench::{Bench, Catalogue};
use crate::around::catalogues;

/// A series that ana watches, bea finished, cai dropped, and dan is up to date with; one that is
/// over; a film ana waits for and one that is out; and nobody's series.
const TITLES: &str = "INSERT INTO titles
        (id, media_type, tmdb_id, title, show_status, release_date, created_at, updated_at)
    VALUES (1, 'tv_show', 5, 'Stored', NULL, NULL, now(), now()),
        (2, 'tv_show', 6, 'Over', 'Ended', NULL, now(), now()),
        (3, 'film', 7, 'Awaited', NULL, NULL, now(), now()),
        (4, 'film', 8, 'Out', NULL, '2020-01-01', now(), now()),
        (5, 'tv_show', 9, 'Nobodys', NULL, NULL, now(), now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    VALUES (1, 1, 1, 'watching', 0, false, now(), now()),
        (2, 2, 1, 'completed', 1, false, now(), now()),
        (3, 3, 1, 'dropped', 0, false, now(), now()),
        (4, 4, 1, 'watching', 1, false, now(), now()),
        (5, 1, 2, 'completed', 0, false, now(), now()),
        (6, 1, 3, 'want_to_watch', 0, false, now(), now()),
        (7, 1, 4, 'want_to_watch', 0, false, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    VALUES (4, 1, 2, now());
    SELECT setval('titles_id_seq', 100), setval('media_items_id_seq', 100);";
const NEWS: &str = "SELECT user_id || ' ' || title || ' | ' || split_part(body, ' · aired', 1)
    FROM notifications ORDER BY user_id";

fn series() -> Value {
    let day = Utc::now().date_naive() - TimeDelta::days(1);
    json!({
        "id": 5, "name": "Larkhollow", "status": "Returning Series", "number_of_seasons": 1,
        "seasons": [{"season_number": 1, "episode_count": 2}],
        "last_episode_to_air":
            {"season_number": 1, "episode_number": 2, "name": "Tides", "air_date": day},
    })
}

fn season() -> Value {
    json!({"season_number": 1, "episodes": [
        {"season_number": 1, "episode_number": 1, "name": "Salt", "air_date": "2020-01-01"},
        {"season_number": 1, "episode_number": 2, "name": "Tides", "air_date": "2020-01-08"},
    ]})
}

async fn films() -> Catalogue {
    let film =
        |id: i32, title: &str| json!({"id": id, "title": title, "release_date": "2031-05-06"});
    Catalogue::new(&[
        ("/tv/5", series()),
        ("/tv/5/season/1", season()),
        (
            "/tv/6",
            json!({"id": 6, "name": "Over", "status": "Ended", "poster_path": "/new.jpg"}),
        ),
        ("/movie/7", film(7, "Awaited")),
        ("/movie/8", film(8, "Out")),
    ])
    .await
}

async fn bench(films: &Catalogue) -> Bench {
    Bench::new(catalogues((films.address(), films.address())), TITLES).await
}

#[tokio::test]
async fn an_episode_is_told_once_to_who_follows_and_hasnt_seen_it() {
    let films = films().await;
    let bench = bench(&films).await;
    let mut told = bench.app.events.listen(1, 1).expect("a session");
    let turn = bench.turn("episode_check").await;
    assert_eq!(turn, "ok: 2 new notifications");
    let expected = [
        "1 New episode: Larkhollow | S01E02 · Tides",
        "2 New episode: Larkhollow | S01E02 · Tides",
    ];
    bench.has(NEWS, &expected).await;
    assert_eq!(told.try_recv().ok(), Some("notification_changed"));
    let bea = "SELECT status::text FROM media_items WHERE id = 2";
    bench.has(bea, &["watching"]).await;
    bench
        .has("SELECT count(*)::text FROM episodes", &["2"])
        .await;
    // The series that is over and the one nobody has aren't asked about.
    let asked = films.asked();
    assert!(
        !asked.iter().any(|path| path == "/tv/6" || path == "/tv/9"),
        "{asked:?}"
    );

    // She finishes it again: the same episode doesn't bring it back.
    bench
        .schema
        .run("UPDATE media_items SET status = 'completed' WHERE id = 2")
        .await;
    assert_eq!(bench.turn("episode_check").await, "ok: 0 new notifications");
    bench.has(bea, &["completed"]).await;
    bench.has(NEWS, &expected).await;
    bench.end().await;
}

#[tokio::test]
async fn a_number_that_is_gone_is_forgotten_and_the_rest_goes_on() {
    let films = films().await;
    films.tell("/tv/5", 404, json!({}));
    let bench = bench(&films).await;
    let turn = bench.turn("tmdb_metadata_resync").await;
    assert_eq!(turn, "ok: 3 titles refreshed");
    let numbers = "SELECT id || ' ' || coalesce(tmdb_id::text, '-') FROM titles ORDER BY id";
    bench
        .has(numbers, &["1 -", "2 6", "3 7", "4 8", "5 9"])
        .await;
    let poster = "SELECT (poster_url LIKE '%/new.jpg')::text FROM titles WHERE id = 2";
    bench.has(poster, &["true"]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_catalogue_that_fails_changes_nothing() {
    let films = Catalogue::new(&[]).await;
    for path in ["/tv/5", "/tv/6", "/movie/7", "/movie/8", "/tv/5/season/1"] {
        films.tell(path, 500, json!({}));
    }
    let bench = bench(&films).await;
    for (key, told) in [
        ("episode_check", "ok: 0 new notifications"),
        ("film_check", "ok: 0 titles refreshed"),
        ("tmdb_metadata_resync", "ok: 0 titles refreshed"),
        ("episode_history_sync", "ok: 2 shows checked"),
    ] {
        assert_eq!(bench.turn(key).await, told, "{key}");
    }
    let numbered = "SELECT count(*)::text FROM titles WHERE tmdb_id IS NOT NULL";
    bench.has(numbered, &["5"]).await;
    bench.end().await;
}

#[tokio::test]
async fn films_are_asked_about_until_they_are_out() {
    let films = films().await;
    let bench = bench(&films).await;
    assert_eq!(bench.turn("film_check").await, "ok: 1 titles refreshed");
    assert_eq!(films.asked(), ["/movie/7"]);
    let day = "SELECT release_date::text FROM titles WHERE id = 3";
    bench.has(day, &["2031-05-06"]).await;
    bench.end().await;
}

#[tokio::test]
async fn the_episodes_of_before_are_filled_in() {
    let films = films().await;
    let bench = bench(&films).await;
    bench
        .schema
        .run("UPDATE titles SET total_seasons = 1 WHERE id = 1")
        .await;
    let turn = bench.turn("episode_history_sync").await;
    assert_eq!(turn, "ok: 2 shows checked");
    let names = "SELECT name FROM episodes WHERE title_id = 1 ORDER BY episode_number";
    bench.has(names, &["Salt", "Tides"]).await;
    bench.end().await;
}

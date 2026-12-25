/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.589490
+ Revised: 	2026/12/25 18:42:36.589490
*/

//! Titles that an import left without a number.

use serde_json::json;

use super::bench::{Bench, Catalogue};
use crate::around::catalogues;

/// A series and a film nobody found, ana has both; bea has the series under its number too.
const TITLES: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
    VALUES (1, 'tv_show', NULL, 'Larkholow', now(), now()),
        (2, 'film', NULL, 'Harbor Lights', now(), now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    VALUES (1, 1, 1, 'watching', 0, false, now(), now()),
        (2, 1, 2, 'completed', 0, false, now(), now());
    SELECT setval('titles_id_seq', 100), setval('media_items_id_seq', 100);";
const THE_SAME: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
    VALUES (3, 'tv_show', 5, 'Larkhollow', now(), now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    VALUES (3, 2, 3, 'watching', 0, false, now(), now());";
const NAMES: &str = "SELECT id || ' ' || coalesce(tmdb_id::text, '-') || ' ' || title
    FROM titles ORDER BY id";

async fn films() -> Catalogue {
    let found = json!({"results": [{"id": 5, "name": "Larkhollow"}]});
    Catalogue::new(&[
        ("/search/tv", found),
        ("/search/movie", json!({"results": []})),
        (
            "/tv/5",
            json!({"id": 5, "name": "Larkhollow", "first_air_date": "2019-01-02"}),
        ),
    ])
    .await
}

async fn bench(films: &Catalogue, more: &str) -> Bench {
    let first = format!("{TITLES}{more}");
    Bench::new(catalogues((films.address(), films.address())), &first).await
}

#[tokio::test]
async fn one_that_is_found_gets_its_number_name_and_details() {
    let films = films().await;
    let bench = bench(&films, "").await;
    let turn = bench.turn("unmatched_title_retry").await;
    // The film turns out to be a series, which its owner has to settle.
    assert_eq!(turn, "ok: 1 titles fixed");
    bench
        .has(NAMES, &["1 5 Larkhollow", "2 - Harbor Lights"])
        .await;
    bench
        .has("SELECT year::text FROM titles WHERE id = 1", &["2019"])
        .await;
    assert_eq!(
        bench.turn("unmatched_title_retry").await,
        "ok: 0 titles fixed"
    );
    bench.end().await;
}

#[tokio::test]
async fn one_that_is_there_already_is_joined_to_it() {
    let films = films().await;
    let bench = bench(&films, THE_SAME).await;
    assert_eq!(
        bench.turn("unmatched_title_retry").await,
        "ok: 1 titles fixed"
    );
    let series = "SELECT count(*)::text FROM titles WHERE media_type = 'tv_show'";
    bench.has(series, &["1"]).await;
    let entries = "SELECT string_agg(user_id::text, ' ' ORDER BY user_id) || ' in '
            || count(DISTINCT title_id)
        FROM media_items WHERE id <> 2";
    bench.has(entries, &["1 2 in 1"]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_match_stays_when_its_details_dont_come() {
    let films = films().await;
    films.tell("/tv/5", 500, json!({}));
    let bench = bench(&films, "").await;
    assert_eq!(
        bench.turn("unmatched_title_retry").await,
        "ok: 1 titles fixed"
    );
    bench
        .has(NAMES, &["1 5 Larkhollow", "2 - Harbor Lights"])
        .await;
    bench.end().await;
}

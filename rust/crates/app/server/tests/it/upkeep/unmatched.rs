/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.589490
+ Revised: 	2026/12/26 20:20:29.731858
*/

//! Titles that an import left without a number.

use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_tvdb::Tvdb;
use renar_platform_settings::Secret;
use serde_json::{Value, json};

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

/// Series 200 of `TheTVDB`, which a file named like a famous one, and the famous one.
const PLANTED: &str =
    "INSERT INTO titles (id, media_type, tmdb_id, tvdb_id, title, created_at, updated_at)
        VALUES (1, 'tv_show', NULL, 200, 'Larkhollow', now(), now()),
            (3, 'tv_show', 5, NULL, 'Larkhollow', now(), now());";

/// A film catalogue that has no series under a number of `TheTVDB`, and finds two by their names.
fn by_name(asked: &Received) -> Canned {
    let one = |id: i32, name: &str| json!({"results": [{"id": id, "name": name}]});
    let body = match (asked.path.as_str(), asked.asked("query")) {
        ("/find/200", _) => json!({"tv_results": []}),
        ("/search/tv", "Larkhollow") => one(5, "Larkhollow"),
        ("/search/tv", "The Amber Tide") => one(6, "The Amber Tide"),
        ("/search/tv", _) => json!({"results": []}),
        ("/tv/6", _) => json!({"id": 6, "name": "The Amber Tide"}),
        _ => return Canned::json(404, &json!({})),
    };
    Canned::json(200, &body)
}

/// Whoever names a series in a file says nothing for everybody else.
#[tokio::test]
async fn one_with_a_number_of_thetvdbs_is_searched_for_by_its_names_there_only() {
    let named = |name: &str, alias: &str| {
        let data = json!({"name": name, "aliases": [{"name": alias}]});
        (200, json!({ "data": data }))
    };
    let kept = ["1 - Larkhollow", "3 5 Larkhollow"];
    let found = ["1 6 The Amber Tide", "3 5 Larkhollow"];
    for (told, fixed, titles) in [
        (named("Obscure", "Nobody's"), 0, kept),
        (named("Obscure", "The Amber Tide"), 1, found),
        ((404, Value::Null), 0, kept),
    ] {
        let films = FakeService::start(by_name).await.expect("a service");
        let answer = move |asked: &Received| match asked.path.as_str() {
            "/login" => Canned::json(200, &json!({"data": {"token": "made-up"}})),
            _ => Canned::json(told.0, &told.1),
        };
        let tvdb = FakeService::start(answer).await.expect("a service");
        let mut outside = catalogues((films.address(), films.address()));
        let key = Secret::new("made-up".to_owned());
        outside.catalogues.tvdb = Tvdb::at((tvdb.address(), tvdb.address()), key);
        let bench = Bench::new(outside, PLANTED).await;
        let turn = bench.turn("unmatched_title_retry").await;
        assert_eq!(turn, format!("ok: {fixed} titles fixed"));
        bench.has(NAMES, &titles).await;
        bench.end().await;
    }
}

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

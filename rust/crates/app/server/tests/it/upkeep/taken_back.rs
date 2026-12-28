/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.328038
+ Revised: 	2026/12/28 08:29:11.842025
*/

//! Episodes that a catalogue takes back, and those another one lent.

use std::time::Duration;

use renar_api_titles::Synced;
use renar_fake_service::{Canned, FakeService, Received};
use serde_json::{Value, json};

use super::bench::{Bench, Catalogue};
use crate::around::catalogues;

/// A series ana saw three episodes of.
const SEEN: &str = "INSERT INTO titles
        (id, media_type, tmdb_id, title, total_seasons, created_at, updated_at)
    VALUES (1, 'tv_show', 5, 'Larkhollow', 1, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, runtime_minutes, updated_at)
        VALUES (1, 1, 1, '2020-01-01', 50, now()), (1, 1, 2, '2020-01-08', 50, now()),
            (1, 1, 3, '2020-01-15', 50, now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    VALUES (1, 1, 1, 'watching', 0, false, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        SELECT 1, 1, n, now() FROM generate_series(1, 3) AS n;
    SELECT setval('titles_id_seq', 100), setval('media_items_id_seq', 100);";
const LISTED: &str = "SELECT season || 'x' || episode_number FROM episodes
    ORDER BY season, episode_number";
const SEEN_ONES: &str = "SELECT count(*)::text FROM episode_watches";

fn series(count: i32) -> Value {
    json!({
        "id": 5, "name": "Larkhollow", "status": "Returning Series", "number_of_seasons": 1,
        "first_air_date": "2020-01-01",
        "seasons": [{"season_number": 1, "episode_count": count}],
    })
}

fn season(numbers: std::ops::RangeInclusive<i32>) -> Value {
    let one = |number| {
        json!({"season_number": 1, "episode_number": number, "name": "One", "runtime": 50,
            "air_date": format!("2020-01-0{number}")})
    };
    json!({"season_number": 1, "episodes": numbers.map(one).collect::<Vec<_>>()})
}

async fn bench(films: &Catalogue, first: &str) -> Bench {
    Bench::new(catalogues((films.address(), films.address())), first).await
}

/// Brings the title up to date as the page of its episodes does.
async fn synced(bench: &Bench) -> Synced {
    let mut work = bench.app.database.begin().await.expect("a connection");
    let title = work.title(1).await.expect("it reads");
    drop(work);
    let title = title.expect("the series");
    let synced = renar_api_titles::sync_series(&bench.app, &title, None).await;
    synced.expect("it is brought up to date")
}

/// The details of the series, stored now.
async fn know(bench: &Bench, count: i32) {
    let details = series(count);
    let store = format!(
        "INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
        VALUES (1, 'details', -1, 'en', '{details}', now())"
    );
    bench.schema.run(&store).await;
}

#[tokio::test]
async fn an_episode_that_a_season_no_longer_has_goes_and_what_was_seen_stays() {
    let films = Catalogue::new(&[("/tv/5", series(2)), ("/tv/5/season/1", season(1..=2))]).await;
    let bench = bench(&films, SEEN).await;
    know(&bench, 2).await;
    assert_eq!(synced(&bench).await, Synced::Whole);
    bench.has(LISTED, &["1x1", "1x2"]).await;
    bench.has(SEEN_ONES, &["3"]).await;
    // It is as the details say now, so nobody is asked again.
    films.asked();
    assert_eq!(synced(&bench).await, Synced::Whole);
    assert_eq!(films.asked(), Vec::<String>::new());
    bench.end().await;
}

/// A copy from before says nothing of today: nothing goes by it, and the caller is told.
#[tokio::test]
async fn an_old_copy_of_a_season_takes_nothing_away_and_is_not_the_whole() {
    let films = Catalogue::new(&[("/tv/5", series(2))]).await;
    films.tell("/tv/5/season/1", 500, json!({}));
    let bench = bench(&films, SEEN).await;
    know(&bench, 2).await;
    let old = season(1..=2);
    let copy = format!(
        "INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
        VALUES (1, 'season', 1, 'en', '{old}', now() - interval '9 days')"
    );
    bench.schema.run(&copy).await;
    assert_eq!(synced(&bench).await, Synced::Partly);
    bench.has(LISTED, &["1x1", "1x2", "1x3"]).await;
    // One of today that can't all be read, or lists nothing, takes nothing away either.
    for answer in [
        json!({"episodes": [{"episode_number": 1}, {"episode_number": "two"}]}),
        json!({"episodes": []}),
    ] {
        films.tell("/tv/5/season/1", 200, answer);
        synced(&bench).await;
        bench.has(LISTED, &["1x1", "1x2", "1x3"]).await;
        bench
            .schema
            .run("DELETE FROM tmdb_cache WHERE kind = 'season'")
            .await;
    }
    bench.end().await;
}

/// A series `TheTVDB` numbered otherwise, three episodes in one season and one in another.
const LENT: &str = "UPDATE titles SET tmdb_id = NULL, tvdb_id = NULL, total_seasons = NULL;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (1, 2, 1, '2020-02-01', now()), (1, 0, 1, '2020-02-01', now());";

#[tokio::test]
async fn a_series_that_gets_its_number_gets_the_episodes_of_that_catalogue() {
    let found = json!({"results": [{"id": 5, "name": "Larkhollow"}]});
    let films = Catalogue::new(&[
        ("/search/tv", found),
        ("/tv/5", series(2)),
        ("/tv/5/season/1", season(1..=2)),
    ])
    .await;
    let bench = bench(&films, &format!("{SEEN}{LENT}")).await;
    // Nothing goes until its own are there.
    films.tell("/tv/5/season/1", 500, json!({}));
    let turn = bench.turn("unmatched_title_retry").await;
    assert_eq!(turn, "ok: 1 titles fixed");
    let every = ["0x1", "1x1", "1x2", "1x3", "2x1"];
    bench.has(LISTED, &every).await;
    films.tell("/tv/5/season/1", 200, season(1..=2));
    let forget = "UPDATE borrowed_episodes SET tried_at = NULL";
    bench.schema.run(forget).await;
    assert_eq!(synced(&bench).await, Synced::Whole);
    bench.has(LISTED, &["1x1", "1x2"]).await;
    bench.has(SEEN_ONES, &["3"]).await;
    bench
        .has("SELECT count(*)::text FROM borrowed_episodes", &["0"])
        .await;
    bench.end().await;
}

/// A series with a number and a list of episodes that `TheTVDB` lent, of two seasons.
const BORROWED: &str = "UPDATE titles SET total_seasons = 2;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (1, 2, 1, '2020-02-01', now()), (1, 0, 1, '2020-02-01', now());
    INSERT INTO borrowed_episodes (title_id) VALUES (1);";
const EVERY: [&str; 5] = ["0x1", "1x1", "1x2", "1x3", "2x1"];

/// One season without an answer keeps the whole lent list, and nobody asks for all of them again soon.
#[tokio::test]
async fn a_lent_list_stays_whole_and_its_catalogue_is_left_alone_for_hours() {
    let films = Catalogue::new(&[("/tv/5/season/1", season(1..=2))]).await;
    films.tell("/tv/5/season/2", 500, json!({}));
    let bench = bench(&films, &format!("{SEEN}{BORROWED}")).await;
    assert_eq!(synced(&bench).await, Synced::Partly);
    bench.has(LISTED, &EVERY).await;
    films.asked();
    films.tell("/tv/5/season/2", 200, season(1..=1));
    assert_eq!(synced(&bench).await, Synced::Partly);
    assert_eq!(films.asked(), Vec::<String>::new());
    let hours = "UPDATE borrowed_episodes SET tried_at = now() - interval '7 hours'";
    bench.schema.run(hours).await;
    assert_eq!(synced(&bench).await, Synced::Whole);
    bench.has(LISTED, &["1x1", "1x2", "2x1"]).await;
    bench.end().await;
}

/// A season of which something can't be read is answered all the same: it doesn't keep the lent list.
#[tokio::test]
async fn a_season_that_cant_be_read_whole_ends_the_borrowing_with_what_can() {
    let muddled = json!({"episodes": [
        {"episode_number": 1, "name": "One", "air_date": "2020-03-01"}, {"episode_number": "two"}]});
    let answers = [
        ("/tv/5/season/1", season(1..=2)),
        ("/tv/5/season/2", muddled),
    ];
    let films = Catalogue::new(&answers).await;
    let bench = bench(&films, &format!("{SEEN}{BORROWED}")).await;
    assert_eq!(synced(&bench).await, Synced::Whole);
    bench.has(LISTED, &["1x1", "1x2", "2x1"]).await;
    let lent = "SELECT title_id::text FROM borrowed_episodes";
    bench.has(lent, &[]).await;
    bench.end().await;
}

/// The title gets another number while the catalogue is still answering about the old one.
#[tokio::test]
async fn an_answer_about_a_number_the_title_no_longer_has_isnt_kept() {
    let slow = |_: &Received| Canned::json(200, &season(1..=2)).after(Duration::from_secs(3));
    let films = FakeService::start(slow).await.expect("a port");
    let outside = catalogues((films.address(), films.address()));
    // A season that is known whole isn't asked for.
    let unknown = format!("{SEEN}DELETE FROM episodes;");
    let bench = Bench::new(outside, &unknown).await;
    let asked = async {
        while films.received().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let (synced, ()) = tokio::join!(synced(&bench), async {
        let asked = tokio::time::timeout(Duration::from_secs(20), asked).await;
        asked.expect("the catalogue is asked");
        let other = "UPDATE titles SET tmdb_id = 6 WHERE id = 1";
        bench.schema.run(other).await;
    });
    assert_eq!(synced, Synced::Partly);
    bench
        .has("SELECT count(*)::text FROM tmdb_cache", &["0"])
        .await;
    bench.has(LISTED, &[]).await;
    bench.end().await;
}

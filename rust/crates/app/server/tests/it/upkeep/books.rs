/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.315498
+ Revised: 	2026/12/28 15:01:07.629501
*/

//! Editions that wait for the book catalogue, and links that wait for Wikidata.

use renar_fake_service::{Canned, FakeService};
use renar_outside_tmdb::Tmdb;
use renar_outside_wikidata::Wikidata;
use renar_platform_settings::Secret;
use serde_json::json;

use super::bench::{Bench, Catalogue};
use crate::around::{catalogues, nobody};
use crate::held::until_one_waits_for;

const ENTRIES: &str = "SELECT media_items.id || ' ' || coalesce(edition_source::text, '-') || ' '
        || coalesce(openlibrary_edition_id, '-')
    FROM media_items LEFT JOIN editions ON editions.id = edition_id ORDER BY media_items.id";
/// ana has two books, of which an import named an edition of the first; bea chose none herself.
const BOOKS: &str = "INSERT INTO titles
        (id, media_type, openlibrary_work_id, title, created_at, updated_at)
    VALUES (1, 'book', 'OL1W', 'Salt Roads', now(), now()),
        (2, 'book', 'OL2W', 'The Amber Tide', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
        created_at, updated_at, wanted_edition_id, edition_source)
    VALUES (1, 1, 1, 'watching', 0, false, now(), now(), 'OL11M', NULL),
        (2, 1, 2, 'watching', 0, false, now(), now(), NULL, NULL),
        (3, 2, 1, 'watching', 0, false, now(), now(), NULL, 'picked'),
        (4, 2, 2, 'watching', 0, false, now(), now(), 'OL11M', NULL);";

async fn library() -> Catalogue {
    let edition = |id: &str, work: &str| {
        json!({
            "key": format!("/books/{id}"), "works": [{"key": format!("/works/{work}")}],
            "languages": [{"key": "/languages/eng"}], "number_of_pages": 200, "covers": [3],
            "isbn_13": ["9780306406157"],
        })
    };
    Catalogue::new(&[
        ("/books/OL11M.json", edition("OL11M", "OL1W")),
        (
            "/works/OL2W/editions.json",
            json!({"entries": [edition("OL21M", "OL2W")]}),
        ),
    ])
    .await
}

#[tokio::test]
async fn each_waiting_entry_gets_its_edition() {
    let books = library().await;
    let bench = Bench::new(catalogues((books.address(), books.address())), BOOKS).await;
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "ok: 3 editions guessed");
    // The edition named for the last one is of another book, so one is guessed.
    let expected = [
        "1 picked OL11M",
        "2 guess OL21M",
        "3 picked -",
        "4 guess OL21M",
    ];
    bench.has(ENTRIES, &expected).await;
    assert_eq!(
        bench.turn("book_edition_guess").await,
        "ok: 0 editions guessed"
    );
    bench.end().await;
}

#[tokio::test]
async fn while_the_catalogue_is_away_they_go_on_waiting() {
    let bench = Bench::new(nobody(), BOOKS).await;
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "ok: 0 editions guessed, 3 put off");
    bench
        .has(ENTRIES, &["1 - -", "2 - -", "3 picked -", "4 - -"])
        .await;
    bench.end().await;
}

/// Links asked about 40, 35 and 2 days ago, and never.
const LINKS: &str = "INSERT INTO titles (id, media_type, openlibrary_work_id, title, created_at,
        updated_at, adaptations_checked_at)
    VALUES (1, 'book', 'OL1W', 'A', now(), now(), now() - interval '40 days'),
        (2, 'book', 'OL2W', 'B', now(), now(), now() - interval '35 days'),
        (3, 'book', 'OL3W', 'C', now(), now(), now() - interval '2 days'),
        (4, 'book', 'OL4W', 'D', now(), now(), NULL);";
const AGES: &str = "SELECT id || ' ' || coalesce(
        round(extract(epoch FROM now() - adaptations_checked_at) / 86400)::text, '-')
    FROM titles ORDER BY id";

#[tokio::test]
async fn links_a_month_old_are_asked_about_again() {
    let empty = |_: &_| Canned::json(200, &json!({"results": {"bindings": []}}));
    let wikidata = FakeService::start(empty).await.expect("a port");
    let mut outside = nobody();
    outside.catalogues.wikidata = Wikidata::at(wikidata.address(), "Renar/tests".to_owned());
    let bench = Bench::new(outside, LINKS).await;
    let turn = bench.turn("adaptations_refresh").await;
    assert_eq!(turn, "ok: 2 titles refreshed");
    bench.has(AGES, &["1 0", "2 0", "3 2", "4 -"]).await;
    assert_eq!(wikidata.received().len(), 2);
    bench.end().await;
}

#[tokio::test]
async fn while_wikidata_is_away_the_run_ends_after_three_and_those_wait_a_day() {
    let more =
        "INSERT INTO titles (id, media_type, openlibrary_work_id, title, created_at, updated_at,
            adaptations_checked_at)
        VALUES (5, 'book', 'OL5W', 'E', now(), now(), now() - interval '34 days'),
            (6, 'book', 'OL6W', 'F', now(), now(), now() - interval '33 days');";
    let bench = Bench::new(nobody(), &format!("{LINKS}{more}")).await;
    let turn = bench.turn("adaptations_refresh").await;
    assert_eq!(turn, "error: run failed, see server logs");
    bench
        .has(AGES, &["1 29", "2 29", "3 2", "4 -", "5 29", "6 33"])
        .await;
    bench.end().await;
}

/// Four films without a number at Wikidata yet, which TMDB has to tell first.
const FILMS: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at,
        adaptations_checked_at)
    SELECT n, 'film', 900 + n, 'F' || n, now(), now(), now() - (40 - n) * interval '1 day'
    FROM generate_series(1, 4) AS n;";

#[tokio::test]
async fn while_tmdb_is_away_the_run_ends_after_three_and_those_wait_a_day() {
    let bench = Bench::new(nobody(), FILMS).await;
    let turn = bench.turn("adaptations_refresh").await;
    assert_eq!(turn, "error: run failed, see server logs");
    bench.has(AGES, &["1 29", "2 29", "3 29", "4 36"]).await;
    bench.end().await;
}

/// Without a key TMDB is never asked: that is how the server is set up, not a failure.
#[tokio::test]
async fn without_a_key_for_tmdb_the_links_of_films_wait_and_nothing_fails() {
    let mut outside = nobody();
    outside.catalogues.tmdb = Tmdb::new(Secret::default());
    let bench = Bench::new(outside, FILMS).await;
    let turn = bench.turn("adaptations_refresh").await;
    assert_eq!(turn, "ok: 0 titles refreshed");
    bench.has(AGES, &["1 29", "2 29", "3 29", "4 29"]).await;
    bench.end().await;
}

/// ana grades her book while an edition is stored for it.
#[tokio::test]
async fn an_edition_is_kept_beside_a_grade_of_the_same_entry() {
    let books = library().await;
    let bench = Bench::new(catalogues((books.address(), books.address())), BOOKS).await;
    let hold = "BEGIN; SELECT FROM media_items WHERE id = 1 FOR UPDATE";
    let mut request = bench.schema.stay(hold).await;
    let grade = async {
        until_one_waits_for(&bench.schema, "'media_items'::regclass").await;
        let grade = "UPDATE media_items SET rating = 80 WHERE id = 1; COMMIT";
        request.tries(grade).await
    };
    let (turn, graded) = tokio::join!(bench.turn("book_edition_guess"), grade);
    assert!(graded, "the request isn't ended for it");
    assert_eq!(turn, "ok: 3 editions guessed");
    bench.end().await;
}

#[tokio::test]
async fn a_book_that_fails_keeps_no_other_waiting() {
    let books = library().await;
    let refuse = "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
            AS $$ BEGIN RAISE EXCEPTION 'not this one'; END; $$;
        CREATE TRIGGER refuse BEFORE UPDATE ON media_items FOR EACH ROW WHEN (new.id = 1)
            EXECUTE FUNCTION refuse();";
    let outside = catalogues((books.address(), books.address()));
    let bench = Bench::new(outside, &format!("{BOOKS}{refuse}")).await;
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "error: run failed, see server logs");
    let expected = ["1 - -", "2 guess OL21M", "3 picked -", "4 guess OL21M"];
    bench.has(ENTRIES, &expected).await;
    bench.schema.run("DROP TRIGGER refuse ON media_items").await;
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "ok: 1 editions guessed");
    bench.end().await;
}

/// Wikidata fails on the oldest title only.
#[tokio::test]
async fn links_that_fail_keep_no_other_waiting() {
    let answer = |asked: &renar_fake_service::Received| {
        let status = if asked.asked("query").contains("OL1W") {
            500
        } else {
            200
        };
        Canned::json(status, &json!({"results": {"bindings": []}}))
    };
    let wikidata = FakeService::start(answer).await.expect("a port");
    let mut outside = nobody();
    outside.catalogues.wikidata = Wikidata::at(wikidata.address(), "Renar/tests".to_owned());
    let bench = Bench::new(outside, LINKS).await;
    let turn = bench.turn("adaptations_refresh").await;
    assert_eq!(turn, "error: run failed, see server logs");
    bench.has(AGES, &["1 29", "2 0", "3 2", "4 -"]).await;
    bench.end().await;
}

#[tokio::test]
async fn a_book_the_catalogue_fails_on_keeps_no_other_waiting() {
    let books = library().await;
    books.tell("/books/OL11M.json", 500, json!({}));
    let bench = Bench::new(catalogues((books.address(), books.address())), BOOKS).await;
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "ok: 1 editions guessed, 2 put off");
    let expected = ["1 - -", "2 guess OL21M", "3 picked -", "4 - -"];
    bench.has(ENTRIES, &expected).await;
    bench.end().await;
}

/// Three books that the catalogue always fails on come before one that it knows.
const FAILING: &str = "INSERT INTO titles
        (id, media_type, openlibrary_work_id, title, created_at, updated_at)
    VALUES (1, 'book', 'OL91W', 'A', now(), now()), (2, 'book', 'OL92W', 'B', now(), now()),
        (3, 'book', 'OL93W', 'C', now(), now()), (4, 'book', 'OL2W', 'D', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
        created_at, updated_at)
    SELECT id, 1, id, 'watching', 0, false, now(), now() FROM titles;";

#[tokio::test]
async fn books_that_always_fail_dont_use_up_every_run() {
    let books = library().await;
    for work in ["OL91W", "OL92W", "OL93W"] {
        books.tell(&format!("/works/{work}/editions.json"), 500, json!({}));
    }
    let outside = catalogues((books.address(), books.address()));
    let bench = Bench::new(outside, FAILING).await;
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "ok: 0 editions guessed, 3 put off");
    let asked = books.asked();
    assert!(!asked.iter().any(|path| path.contains("OL2W")), "{asked:?}");
    let turn = bench.turn("book_edition_guess").await;
    assert_eq!(turn, "ok: 1 editions guessed, 3 put off");
    let expected = ["1 - -", "2 - -", "3 - -", "4 guess OL21M"];
    bench.has(ENTRIES, &expected).await;
    bench.end().await;
}

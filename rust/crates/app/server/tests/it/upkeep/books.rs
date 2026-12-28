/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:42:36.315498
+ Revised: 	2026/12/28 04:41:26.284603
*/

//! Editions that wait for the book catalogue, and links that wait for Wikidata.

use renar_fake_service::{Canned, FakeService};
use renar_outside_wikidata::Wikidata;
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
    assert_eq!(turn, "ok: 0 editions guessed");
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
async fn while_wikidata_is_away_the_run_ends_and_the_first_waits_a_day() {
    let bench = Bench::new(nobody(), LINKS).await;
    let turn = bench.turn("adaptations_refresh").await;
    assert_eq!(turn, "error: run failed, see server logs");
    bench.has(AGES, &["1 29", "2 35", "3 2", "4 -"]).await;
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

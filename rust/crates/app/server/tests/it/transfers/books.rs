/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.204272
+ Revised: 	2026/12/28 08:29:11.450784
*/

//! Books: what they are comes from Open Library, how far someone is from the file.

use renar_fake_service::{Canned, FakeService, Received};
use serde_json::{Value, json};

use super::{PLAIN, import, renar, server};
use crate::around::catalogues;
use crate::running::Running;

const PRIDE: &str = "OL66554W";
const EMMA: &str = "OL66562W";
const ENTRIES: &str =
    "SELECT concat_ws('|', openlibrary_work_id, title, year, titles.page_count, pages_read,
        edition_pages, openlibrary_edition_id, edition_source, wanted_edition_id)
    FROM media_items JOIN titles ON titles.id = title_id
    LEFT JOIN editions ON editions.id = edition_id ORDER BY media_items.id";

fn answer(asked: &Received) -> Canned {
    let doc = json!({"key": format!("/works/{PRIDE}"), "title": "Pride and Prejudice",
        "author_name": ["Jane Austen"], "author_key": ["OL21594A"], "first_publish_year": 1813,
        "number_of_pages_median": 351});
    let edition = |work: &str| {
        json!({"key": asked.path.trim_end_matches(".json"), "works": [{"key": work}],
            "number_of_pages": 432, "isbn_13": ["9780141439518"]})
    };
    let body = match asked.path.as_str() {
        "/works/OL66554W.json" => json!({"key": "/works/OL66554W", "title": "Pride and Prejudice"}),
        "/works/OL66562W.json" => json!({"key": "/works/OL66562W", "title": "Emma"}),
        "/works/OL9W.json" => {
            json!({"type": {"key": "/type/redirect"}, "location": "/works/OL66554W"})
        }
        "/search.json" if asked.asked("q").contains(PRIDE) => json!({"docs": [doc]}),
        "/search.json" => json!({"docs": []}),
        "/books/OL1M.json" => edition("/works/OL66554W"),
        "/books/OL2M.json" => edition("/works/OL1W"),
        _ => return Canned::json(404, &json!({})),
    };
    Canned::json(200, &body)
}

fn book(work: &str, fields: &Value) -> Value {
    let mut row = json!({"source": "books", "ref": work, "title": "Pride and Prejudice",
        "status": "watching", "page_count": 9, "year": 1999,
        "authors": [{"source": "authors", "ref": "OL21594A", "name": "Jane Austen"}, {"name": " "}, 7],
        "pages_read": 120, "edition_pages": 400});
    let fields = fields.as_object().expect("fields").clone();
    row.as_object_mut().expect("a row").extend(fields);
    row
}

fn edition(id: &str, source: &Value) -> Value {
    json!({"edition": {"source": "editions", "ref": id, "isbn_13": null}, "edition_source": source})
}

fn library(rows: &Value) -> Vec<u8> {
    renar(&json!({"library": rows}))
}

async fn beside(books: &FakeService) -> Running {
    Running::beside(catalogues(("http://127.0.0.1:9", books.address())), "").await
}

#[tokio::test]
async fn a_book_comes_back_with_its_edition_and_never_fewer_pages() {
    let books = FakeService::start(answer).await.expect("a service");
    let server = beside(&books).await;
    let file = json!([
        book(PRIDE, &edition("OL1M", &json!("isbn"))),
        book(EMMA, &edition("OL2M", &json!("picked")))
    ]);
    assert_eq!(
        import(&server, PLAIN, &library(&file)).await,
        json!({"library_entries": 2})
    );
    let fewer = json!([book(PRIDE, &json!({"pages_read": 50}))]);
    assert_eq!(
        import(&server, PLAIN, &library(&fewer)).await,
        json!({"library_skipped": 1})
    );
    // A work that was joined to another leads to the book its reader has.
    let more = json!([book("OL9W", &json!({"pages_read": 300}))]);
    assert_eq!(
        import(&server, PLAIN, &library(&more)).await,
        json!({"library_updated": 1})
    );
    let schema = server.stop().await;
    let kept = schema.lines(ENTRIES).await;
    assert_eq!(
        kept[0],
        "OL66554W|Pride and Prejudice|1813|351|300|400|OL1M|isbn"
    );
    // An edition of another work is none of this one's.
    assert_eq!(kept[1], "OL66562W|Emma|120|400");
    schema.remove().await;
}

#[tokio::test]
async fn an_id_that_leads_nowhere_leaves_the_name() {
    let books = FakeService::start(answer).await.expect("a service");
    let server = beside(&books).await;
    let gone = json!({"title": "Gone", "pages_read": -1, "edition_pages": 0, "page_count": "many"});
    let file = json!([
        book("OL5W", &gone),
        book("OL1W} UNION {", &json!({"title": "Odd"})),
        book("603", &json!({"title": "A film's"})),
        book("OL5W", &json!({"title": " "}))
    ]);
    let done = import(&server, PLAIN, &library(&file)).await;
    assert_eq!(done, json!({"library_entries": 3, "library_skipped": 1}));
    let asked = books.received();
    assert!(
        asked
            .iter()
            .all(|one| !one.path.contains("UNION") && !one.path.contains("603"))
    );
    let schema = server.stop().await;
    let numbers = "SELECT count(*)::text FROM titles
        WHERE coalesce(openlibrary_work_id, tmdb_id::text) IS NOT NULL";
    assert_eq!(schema.lines(numbers).await, ["0"]);
    let kept = "SELECT concat_ws('|', title, pages_read, edition_pages) FROM media_items
        JOIN titles ON titles.id = title_id ORDER BY media_items.id";
    assert_eq!(
        schema.lines(kept).await,
        ["Gone|0", "Odd|120|400", "A film's|120|400"]
    );
    schema.remove().await;
}

/// While Open Library is silent, a file doesn't tell everyone what a book is: only its name is
/// kept, which is filled in later. An edition its reader chose is waited for, a guess is not.
#[tokio::test]
async fn while_open_library_is_silent_the_chosen_edition_is_waited_for() {
    let server = server("").await;
    let file = json!([
        book(PRIDE, &edition("OL1M", &json!(7))),
        book(EMMA, &edition("OL3M", &json!("guess")))
    ]);
    assert_eq!(
        import(&server, PLAIN, &library(&file)).await,
        json!({"library_entries": 2})
    );
    let again = import(&server, PLAIN, &library(&file)).await;
    assert_eq!(again, json!({"library_skipped": 2}), "it waits already");
    let schema = server.stop().await;
    let kept = [
        "OL66554W|Pride and Prejudice|120|400|OL1M",
        "OL66562W|Pride and Prejudice|120|400",
    ];
    assert_eq!(schema.lines(ENTRIES).await, kept);
    let authors = "SELECT count(*)::text FROM title_authors";
    assert_eq!(schema.lines(authors).await, ["0"]);
    schema.remove().await;
}

/// An edition that is stored here, because another reader has it, is given at once.
#[tokio::test]
async fn an_edition_stored_here_needs_no_open_library() {
    let first = format!(
        "INSERT INTO titles (id, media_type, openlibrary_work_id, title, created_at, updated_at)
        VALUES (1, 'book', '{PRIDE}', 'Pride and Prejudice', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO editions (title_id, openlibrary_edition_id, page_count)
        VALUES (1, 'OL1M', 432);"
    );
    let server = server(&first).await;
    let file = json!([book(PRIDE, &edition("OL1M", &json!("isbn")))]);
    import(&server, PLAIN, &library(&file)).await;
    let schema = server.stop().await;
    let kept = ["OL66554W|Pride and Prejudice|120|400|OL1M|isbn"];
    assert_eq!(schema.lines(ENTRIES).await, kept);
    schema.remove().await;
}

/// One edition without an answer doesn't end the questions about the others.
#[tokio::test]
async fn the_edition_after_one_that_fails_is_still_asked_for() {
    let books = FakeService::start(|asked: &Received| match asked.path.as_str() {
        "/books/OL7M.json" => Canned::json(500, &json!({})),
        _ => answer(asked),
    });
    let books = books.await.expect("a service");
    let server = beside(&books).await;
    let file = json!([
        book(EMMA, &edition("OL7M", &json!("picked"))),
        book(PRIDE, &edition("OL1M", &json!("isbn")))
    ]);
    import(&server, PLAIN, &library(&file)).await;
    let schema = server.stop().await;
    let editions = "SELECT concat_ws('|', openlibrary_work_id, openlibrary_edition_id,
            wanted_edition_id)
        FROM media_items JOIN titles ON titles.id = title_id
        LEFT JOIN editions ON editions.id = edition_id ORDER BY openlibrary_work_id";
    let kept = ["OL66554W|OL1M", "OL66562W|OL7M"];
    assert_eq!(schema.lines(editions).await, kept);
    schema.remove().await;
}

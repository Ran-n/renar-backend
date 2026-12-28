/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:10:52.849403
+ Revised: 	2026/12/28 13:19:17.644759
*/

//! With the catalogues away, the limits, and what only premium may.

use renar_fake_service::{Canned, FakeService, Received};
use serde_json::{Value, json};

use super::{FILM, TITLES, read, token};
use crate::around::{catalogues, nobody};
use crate::running::Running;

const PREMIUM: &str = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 1;";
/// A book the catalogue knows, and a series with a season nobody stored.
const MORE: &str =
    "INSERT INTO titles (id, media_type, openlibrary_work_id, title, created_at, updated_at)
        VALUES (3, 'book', 'OL1W', 'Salt Roads', now(), now());
    UPDATE titles SET total_seasons = 2 WHERE id = 1;";
/// The artwork id of `/poster.jpg`.
const ARTWORK: &str = r#"{"artwork_id": "L3Bvc3Rlci5qcGc"}"#;

fn detail(body: &[u8]) -> Value {
    read(body)["detail"].clone()
}

#[tokio::test]
async fn what_needs_a_catalogue_says_so_and_the_rest_goes_on() {
    let first = format!("{TITLES}{MORE}{PREMIUM}");
    let server = Running::beside(nobody(), &first).await;
    let book = r#"{"media_type": "book", "title_id": 3}"#;
    assert_eq!(server.ask("POST /media", &token(1), book).await.status, 201);
    let isbn = r#"{"isbn": "9780306406157"}"#;
    let edition = server.ask("PATCH /media/1", &token(1), isbn).await;
    let refusal = (edition.status, detail(&edition.body));
    assert_eq!(refusal, (502, json!("The book catalog is unavailable")));
    let series = r#"{"media_type": "tv_show", "title_id": 1, "status": "watching"}"#;
    assert_eq!(
        server.ask("POST /media", &token(1), series).await.status,
        201
    );
    let poster = server.ask("PUT /media/2/poster", &token(1), ARTWORK).await;
    let refusal = (poster.status, detail(&poster.body));
    assert_eq!(refusal, (502, json!("The image catalog is unavailable")));
    assert_eq!(
        server
            .ask("PUT /media/2/episodes/1/1", &token(1), "{}")
            .await
            .status,
        200
    );
    let place = r#"{"season": 1, "episode": 1, "screen": "tv", "provider_id": 8}"#;
    let placed = server
        .ask("PUT /media/2/watch-place", &token(1), place)
        .await;
    let refusal = (placed.status, detail(&placed.body));
    assert_eq!(refusal, (422, json!("Unknown streaming service")));
    for call in [
        "GET /media/2/episodes",
        "GET /upcoming/history",
        "GET /media?lang=gl",
    ] {
        assert_eq!(server.ask(call, &token(1), "").await.status, 200, "{call}");
    }
    let schema = server.stop().await;
    let kept = "SELECT coalesce(screen::text, '-') FROM episode_watches";
    assert_eq!(schema.lines(kept).await, ["-"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_page_and_the_custom_pictures_go_by_the_plan() {
    let server = Running::beside(nobody(), TITLES).await;
    assert_eq!(server.ask("POST /media", &token(1), FILM).await.status, 201);
    let size = async |server: &Running| {
        let answer = server.ask("GET /media?limit=500", &token(1), "").await;
        let size = answer
            .headers
            .iter()
            .find(|(name, _)| name == "x-page-size");
        size.map(|(_, size)| size.clone()).unwrap_or_default()
    };
    assert_eq!(size(&server).await, "60");
    for (call, body) in [
        ("PUT /media/1/poster", ARTWORK),
        ("PUT /media/1/backdrop", "{}"),
        ("PUT /media/1/episodes/1/1/still", ARTWORK),
    ] {
        let refused = server.ask(call, &token(1), body).await;
        assert_eq!(refused.status, 403, "{call}");
    }
    let cleared = server.ask("DELETE /media/1/poster", &token(1), "").await;
    assert_eq!(cleared.status, 200);
    server.schema.run(PREMIUM).await;
    assert_eq!(size(&server).await, "240");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_list_holds_no_more_than_its_most() {
    let full = "INSERT INTO lists (id, user_id, name, created_at, updated_at)
            VALUES (7, 1, 'Full', now(), now());
        INSERT INTO titles (id, media_type, title, created_at, updated_at)
            SELECT n, 'film', 'T' || n, now(), now() FROM generate_series(1001, 3000) AS n;
        INSERT INTO list_items (list_id, title_id, position, created_at)
            SELECT 7, n, n, now() FROM generate_series(1001, 3000) AS n;";
    let server = Running::beside(nobody(), &format!("{TITLES}{full}")).await;
    let item = r#"{"media_type": "tv_show", "title_id": 1}"#;
    let refused = server.ask("POST /lists/7/items", &token(1), item).await;
    let reason = json!("A list holds at most 2000 titles");
    assert_eq!((refused.status, detail(&refused.body)), (409, reason));
    server.stop().await.remove().await;
}

/// A book nobody could match, and the catalogue's own of that name with an edition that is stored.
const UNMATCHED: &str = "INSERT INTO titles (id, media_type, openlibrary_work_id, title, created_at, updated_at)
        VALUES (3, 'book', 'OL1W', 'Salt Roads', now(), now()), (4, 'book', NULL, 'Salt roads', now(), now()),
            (5, 'book', 'OL2W', 'The Amber Tide', now(), now());
    INSERT INTO editions (id, title_id, openlibrary_edition_id) VALUES (7, 3, 'OL11M'), (8, 5, 'OL21M');
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (1, 1, 4, 'watching', 0, false, now(), now());";

/// Editions of two books by their number and one by its ISBN, another that isn't there, and the rest fails.
fn editions(asked: &Received) -> Canned {
    let edition = |id: &str, work: &str| json!({"key": format!("/books/{id}"), "works": [{"key": format!("/works/{work}")}]});
    match asked.path.as_str() {
        "/books/OL11M.json" => Canned::json(200, &edition("OL11M", "OL1W")),
        "/books/OL21M.json" | "/isbn/9780306406157.json" => {
            Canned::json(200, &edition("OL21M", "OL2W"))
        }
        "/isbn/9781861972712.json" => Canned::json(404, &json!({})),
        _ => Canned::json(500, &json!({})),
    }
}

/// The entry of a book moves to the catalogue's only with an edition of it.
#[tokio::test]
async fn an_edition_that_cant_be_had_moves_no_entry() {
    let books = FakeService::start(editions).await.expect("a port");
    let outside = catalogues((books.address(), books.address()));
    let server = Running::beside(outside, &format!("{TITLES}{UNMATCHED}")).await;
    let on = "SELECT title_id || ' ' || coalesce(edition_id::text, '-') FROM media_items";
    for (edition, refusal) in [
        (
            r#""edition_id": 8"#,
            (422, "That edition belongs to another book"),
        ),
        (r#""edition_id": 9"#, (404, "Not found")),
        (
            r#""isbn": "9780306406157""#,
            (422, "That edition belongs to another book"),
        ),
        (
            r#""isbn": "9781861972712""#,
            (404, "No book with that ISBN"),
        ),
        (
            r#""isbn": "9783161484100""#,
            (502, "The book catalog is unavailable"),
        ),
    ] {
        let change = format!("{{\"title_id\": 3, {edition}}}");
        let refused = server.ask("PATCH /media/1", &token(1), &change).await;
        let (status, reason) = refusal;
        assert_eq!(
            (refused.status, detail(&refused.body)),
            (status, json!(reason))
        );
        assert_eq!(server.schema.lines(on).await, ["4 -"], "{edition}");
    }
    let change = r#"{"title_id": 3, "edition_id": 7}"#;
    let moved = server.ask("PATCH /media/1", &token(1), change).await;
    assert_eq!(moved.status, 200);
    assert_eq!(server.schema.lines(on).await, ["3 7"]);
    server.stop().await.remove().await;
}

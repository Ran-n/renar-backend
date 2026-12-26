/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.499726
+ Revised: 	2026/12/26 03:16:37.573721
*/

//! The catalogue when its sources misbehave, which the recorded contract doesn't show.

use std::sync::{Arc, Mutex};

use chrono::Utc;
use renar_fake_service::{Canned, FakeService};
use renar_model_auth::access_token;
use serde_json::{Value, json};

use crate::around::catalogues;
use crate::running::{Answer, KEY, Running};

/// A series and two books that turn out to be one.
const TITLES: &str = "INSERT INTO titles (id, media_type, tmdb_id, openlibrary_work_id, title, created_at, updated_at)
    VALUES (1, 'tv_show', 5, NULL, 'Larkhollow', now(), now()),
        (2, 'book', NULL, 'OL2W', 'The Amber Tide (old)', now(), now()),
        (3, 'book', NULL, 'OL1W', 'The Amber Tide', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO comments (id, user_id, title_id, text, created_at) VALUES (1, 1, 2, 'Salt.', now());";
const OLD: &str = "UPDATE tmdb_cache SET fetched_at = now() - interval '9 days'";

/// What the film catalogue answers now.
type Told = Arc<Mutex<Value>>;

fn details() -> Value {
    json!({
        "id": 5, "name": "Larkhollow", "first_air_date": "2019-01-02", "status": "Ended",
        "number_of_seasons": 1, "vote_average": 7.5, "vote_count": 3,
        "credits": {"cast": [{"id": 8, "name": "Mara Vale"}], "crew": []},
    })
}

fn book(path: &str) -> Canned {
    let body = match path {
        "/works/OL2W.json" => json!({"type": {"key": "/type/redirect"}, "location": "/works/OL1W"}),
        "/works/OL3W.json" => json!({"key": "/works/OL3W"}),
        "/works/OL1W.json" => json!({"key": "/works/OL1W", "title": "The Amber Tide"}),
        _ => json!({"docs": []}),
    };
    Canned::json(200, &body)
}

struct Scene {
    server: Running,
    told: Told,
    films: FakeService,
    _books: FakeService,
    token: String,
}

impl Scene {
    async fn new() -> Self {
        let told: Told = Arc::new(Mutex::new(details()));
        let films = Arc::clone(&told);
        let films = move |_: &_| Canned::json(200, &films.lock().expect("the answer"));
        let films = FakeService::start(films).await.expect("a port");
        let books = FakeService::start(|asked| book(&asked.path)).await;
        let books = books.expect("a port");
        let outside = catalogues((films.address(), books.address()));
        Self {
            server: Running::beside(outside, TITLES).await,
            told,
            films,
            _books: books,
            token: access_token(1, KEY, (Utc::now(), 5)),
        }
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        let call = format!("GET {path}");
        let Answer { status, body, .. } = self.server.ask(&call, &self.token, "").await;
        (status, serde_json::from_slice(&body).expect("JSON"))
    }

    fn tell(&self, answer: Value) {
        *self.told.lock().expect("the answer") = answer;
    }
}

#[tokio::test]
async fn a_stored_answer_outlives_the_catalogue() {
    let scene = Scene::new().await;
    let (status, first) = scene.get("/catalog/1").await;
    assert_eq!((status, &first["title"]), (200, &json!("Larkhollow")));
    // The credits came along, so nobody is asked for them.
    let asked = scene.films.received().len();
    let (_, credits) = scene.get("/catalog/1/credits").await;
    assert_eq!(credits["cast"][0]["name"], "Mara Vale");
    assert_eq!((asked, scene.films.received().len()), (1, 0));
    scene.server.schema.run(OLD).await;
    scene.tell(json!([]));
    let (status, _) = scene.get("/catalog/1/seasons/1").await;
    assert_eq!(status, 502);
    assert_eq!(scene.get("/catalog/1/credits").await, (200, credits));
    let facts = "SELECT show_status || ' ' || year FROM titles WHERE id = 1";
    assert_eq!(scene.server.schema.lines(facts).await, ["Ended 2019"]);
    scene.server.stop().await.remove().await;
}

#[tokio::test]
async fn an_answer_of_another_form_is_the_catalogues_fault() {
    let scene = Scene::new().await;
    scene.tell(json!({"name": "Larkhollow", "seasons": [7]}));
    let unavailable = json!({"detail": "The film catalog is unavailable"});
    assert_eq!(scene.get("/catalog/1").await, (502, unavailable));
    scene.server.stop().await.remove().await;
}

#[tokio::test]
async fn a_book_that_was_joined_to_another_takes_its_comments_along() {
    let scene = Scene::new().await;
    let (status, page) = scene.get("/catalog/2").await;
    assert_eq!((status, &page["id"]), (200, &json!(3)));
    let schema = &scene.server.schema;
    let comments = "SELECT title_id::text FROM comments";
    assert_eq!(schema.lines(comments).await, ["3"]);
    let leads = "SELECT old_id || ' ' || new_id FROM title_redirects";
    assert_eq!(schema.lines(leads).await, ["2 3"]);
    assert_eq!(scene.get("/catalog/2").await.1["id"], 3);
    scene.server.stop().await.remove().await;
}

/// Whoever brings a book in while its catalogue is silent names it for everybody, until its page
/// is opened. Reading the page again writes nothing.
#[tokio::test]
async fn the_page_of_a_book_gives_it_its_own_name() {
    let scene = Scene::new().await;
    let schema = &scene.server.schema;
    schema
        .run("UPDATE titles SET title = 'Not its name' WHERE id = 3")
        .await;
    let (status, page) = scene.get("/catalog/3").await;
    assert_eq!((status, &page["title"]), (200, &json!("The Amber Tide")));
    let stored = "SELECT title || ' ' || updated_at FROM titles WHERE id = 3";
    let first = schema.lines(stored).await;
    assert!(first[0].starts_with("The Amber Tide "), "{first:?}");
    assert_eq!(scene.get("/catalog/3").await.0, 200);
    assert_eq!(schema.lines(stored).await, first);
    scene.server.stop().await.remove().await;
}

/// A work without a name goes by its id in what the catalogue answers, which names nothing.
#[tokio::test]
async fn a_book_its_catalogue_has_no_name_for_keeps_its_own() {
    let scene = Scene::new().await;
    let schema = &scene.server.schema;
    schema
        .run("UPDATE titles SET openlibrary_work_id = 'OL3W' WHERE id = 3")
        .await;
    let (status, page) = scene.get("/catalog/3").await;
    assert_eq!((status, &page["title"]), (200, &json!("The Amber Tide")));
    let stored = "SELECT title FROM titles WHERE id = 3";
    assert_eq!(schema.lines(stored).await, ["The Amber Tide"]);
    scene.server.stop().await.remove().await;
}

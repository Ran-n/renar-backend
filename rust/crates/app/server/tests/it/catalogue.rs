/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.499726
+ Revised: 	2026/12/28 13:19:17.399703
*/

//! The catalogue when its sources misbehave, which the recorded contract doesn't show.

use std::sync::{Arc, Mutex};

use chrono::Utc;
use renar_fake_service::{Canned, FakeService};
use renar_model_auth::access_token;
use renar_outside_tmdb::Tmdb;
use renar_outside_wikidata::Wikidata;
use renar_platform_settings::Secret;
use serde_json::{Value, json};

use crate::around::{catalogues, nobody};
use crate::held::until_it_waits_for;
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

impl Scene {
    /// A title's public page, asked without a token in Galician first: its status and its HTML.
    async fn page(&self, title: u32) -> (u16, String) {
        let Answer { status, body, .. } = self.whole_page(title).await;
        (status, String::from_utf8(body).expect("text"))
    }

    async fn whole_page(&self, title: u32) -> Answer {
        let ask = format!(
            "GET /t/{title} HTTP/1.1\r\nHost: renar.test\r\nAccept-Language: gl-ES,es;q=0.8\r\nConnection: close\r\n\r\n"
        );
        self.server.send(ask.as_bytes()).await
    }

    /// How long a title's public page may be kept, if it is there.
    async fn kept(&self, title: u32) -> (u16, String) {
        let page = self.whole_page(title).await;
        let mut headers = page.headers.into_iter();
        let kept = headers.find(|(name, _)| name == "cache-control");
        (page.status, kept.map(|(_, kept)| kept).unwrap_or_default())
    }
}

#[tokio::test]
async fn anyone_sees_the_page_of_a_series_and_of_a_book() {
    let scene = Scene::new().await;
    let mut series = details();
    series["overview"] = json!("Two sisters keep a lighthouse.");
    series["poster_path"] = json!("/a.jpg");
    scene.tell(series);
    let (status, page) = scene.page(1).await;
    assert_eq!(status, 200);
    let poster = "http://renar.test/images/titles/1/poster?size=w500";
    for said in [
        "<html lang=\"gl\">",
        "<title>Larkhollow (2019) · Renar</title>",
        "Two sisters keep a lighthouse.",
        &format!("<meta property=\"og:image\" content=\"{poster}\">"),
        "Obter Renar",
        "not endorsed or certified by TMDB",
    ] {
        assert!(page.contains(said), "{said} in {page}");
    }
    assert!(!page.contains("{{"), "{page}");
    let (status, page) = scene.page(3).await;
    assert_eq!(status, 200);
    assert!(page.contains("<h1>The Amber Tide</h1>") && page.contains("Open Library"));
    assert!(!page.contains("<img"), "{page}");
    scene.server.stop().await.remove().await;
}

/// A proxy's word counts as it does for the rest of the server: the last scheme named, from a proxy that is trusted.
#[tokio::test]
async fn the_public_page_names_its_poster_as_the_proxy_was_asked() {
    let mut series = details();
    series["poster_path"] = json!("/a.jpg");
    let films = FakeService::start(move |_: &_| Canned::json(200, &series)).await;
    let films = films.expect("a port");
    let outside = catalogues((films.address(), films.address()));
    let trusted = [("TRUST_PROXY_HEADERS", "true")];
    let server = Running::with((outside, TITLES), &trusted).await;
    let ask = "GET /t/1 HTTP/1.1\r\nHost: renar.test\r\nX-Forwarded-Proto: http, https\r\nConnection: close\r\n\r\n";
    let page = server.send(ask.as_bytes()).await.body;
    let page = String::from_utf8(page).expect("text");
    let named = "\"https://renar.test/images/titles/1/poster?size=w500\"";
    assert!(page.contains(named), "{page}");
    server.stop().await.remove().await;
}

#[tokio::test]
async fn markup_in_a_name_stays_text_on_the_public_page() {
    let scene = Scene::new().await;
    let mut series = details();
    series["name"] = json!("<script>alert(1)</script> \"{{app}}\"");
    scene.tell(series);
    let (_, page) = scene.page(1).await;
    assert!(!page.contains("<script"), "{page}");
    assert!(
        page.contains("<h1>&lt;script&gt;alert(1)&lt;/script&gt; &quot;{{app}}&quot; (2019)</h1>")
    );
    scene.server.stop().await.remove().await;
}

#[tokio::test]
async fn the_public_page_says_so_when_there_is_no_title() {
    let scene = Scene::new().await;
    let (status, page) = scene.page(99).await;
    assert_eq!(status, 404);
    assert!(page.contains("Este título non está en Renar"), "{page}");
    assert_eq!(scene.page(0).await.0, 404);
    scene.server.stop().await.remove().await;
}

#[tokio::test]
async fn the_public_page_has_the_name_while_the_catalogue_is_away() {
    let scene = Scene::new().await;
    scene.tell(json!([]));
    let (status, page) = scene.page(1).await;
    assert_eq!(status, 200);
    assert!(page.contains("<h1>Larkhollow</h1>"), "{page}");
    // Whoever comes when it is back sees the rest.
    assert_eq!(scene.kept(1).await, (200, "no-store".to_owned()));
    scene.tell(details());
    let (status, kept) = scene.kept(1).await;
    assert!(status == 200 && kept.contains("max-age"), "{kept}");
    scene.server.stop().await.remove().await;
}

/// Its owner typed it, so nobody who tries numbers may read it.
#[tokio::test]
async fn a_title_no_catalogue_knows_has_no_public_page() {
    let scene = Scene::new().await;
    let typed = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (7, 'film', 'The Long Quay', now(), now()), (8, 'book', 'Salt Roads', now(), now())";
    scene.server.schema.run(typed).await;
    for (title, name) in [(7, "The Long Quay"), (8, "Salt Roads")] {
        let (status, page) = scene.page(title).await;
        assert!(status == 404 && !page.contains(name), "{page}");
    }
    scene.server.stop().await.remove().await;
}

/// A server without a key for the film catalogue still has the names of its titles.
#[tokio::test]
async fn the_public_page_has_the_stored_name_without_a_key() {
    let mut outside = nobody();
    outside.catalogues.tmdb = Tmdb::at(("", ""), Secret::default());
    let server = Running::beside(outside, TITLES).await;
    let page = server.ask("GET /t/1", "", "").await;
    assert_eq!(page.status, 200);
    let page = String::from_utf8(page.body).expect("text");
    assert!(page.contains("<h1>Larkhollow</h1>"), "{page}");
    server.stop().await.remove().await;
}

/// While the catalogue is away, not every screen that lists the services asks it again.
#[tokio::test]
async fn a_failure_of_the_list_of_services_is_remembered() {
    let scene = Scene::new().await;
    scene.tell(json!([]));
    assert_eq!(scene.get("/streaming/providers").await.0, 200);
    assert!(!scene.films.received().is_empty());
    for _ in 0..3 {
        assert_eq!(scene.get("/streaming/providers").await.0, 200);
    }
    assert_eq!(scene.films.received().len(), 0);
    scene.server.stop().await.remove().await;
}

/// A platform's logo is one of this server's pictures, fetched once for everybody. No device is sent to the
/// catalogue's own host for it.
#[tokio::test]
async fn a_service_has_its_logo_from_this_server() {
    let picture = b"\xff\xd8\xff a logo".as_slice();
    let services = [
        ("/stream.jpg", 1),
        (" /hub.png ", 2),
        ("//elsewhere.example/x.jpg", 3),
        ("/drawn.svg", 4),
        ("", 5),
    ];
    let services = services.map(|(path, id)| {
        json!({"provider_id": id, "provider_name": format!("S{id}"), "logo_path": path,
            "display_priority": id})
    });
    let films = FakeService::start(move |asked: &_| match asked.path.as_str() {
        "/w92/stream.jpg" | "/w92/hub.png" => Canned::new(200, "image/jpeg", picture),
        _ => Canned::json(200, &json!({ "results": services })),
    });
    let films = films.await.expect("a port");
    let outside = catalogues((films.address(), films.address()));
    // The recorded pictures took the first numbers without counting them.
    let first = "SELECT setval('images_id_seq', 10)";
    let server = Running::beside(outside, first).await;
    let token = access_token(1, KEY, (Utc::now(), 5));
    let told = server.ask("GET /streaming/providers", &token, "").await;
    let told: Value = serde_json::from_slice(&told.body).expect("JSON");
    let logos: Vec<Option<&str>> = (0..5).map(|n| told[n]["logo_url"].as_str()).collect();
    let [stream, hub] = [logos[0], logos[1]].map(|logo| logo.expect("a logo"));
    assert_eq!(logos[2..], [None; 3]);
    drop(films.received());
    for logo in [stream, hub, stream, hub] {
        assert!(logo.starts_with("/images/"), "{logo}");
        let given = server.ask(&format!("GET {logo}"), "", "").await;
        assert_eq!((given.status, given.body.as_slice()), (200, picture));
    }
    let asked: Vec<String> = films
        .received()
        .into_iter()
        .map(|asked| asked.path)
        .collect();
    assert_eq!(asked, ["/w92/stream.jpg", "/w92/hub.png"]);
    server.stop().await.remove().await;
}

/// The page of a book whose films nobody here has makes them one after the other. Whoever makes the same ones in
/// another order isn't in its way.
#[tokio::test]
async fn the_titles_a_book_became_are_never_held_together_while_they_are_made() {
    let link = |number: &str| json!({"movie": {"value": number}, "match": {"value": "direct"}});
    let links = json!({"results": {"bindings": [link("20"), link("10")]}});
    let wikidata = FakeService::start(move |_: &_| Canned::json(200, &links)).await;
    let wikidata = wikidata.expect("a port");
    let film = |_: &_| Canned::json(200, &json!({"title": "Salt Roads"}));
    let films = FakeService::start(film).await.expect("a port");
    let mut outside = catalogues((films.address(), films.address()));
    outside.catalogues.wikidata = Wikidata::at(wikidata.address(), "Renar/tests".to_owned());
    let server = Running::beside(outside, TITLES).await;
    let make = |number: i32| {
        format!(
            "INSERT INTO titles (media_type, tmdb_id, title, created_at, updated_at)
                VALUES ('film', {number}, 'Z', now(), now()) ON CONFLICT DO NOTHING"
        )
    };
    let mut other = server.schema.stay(&format!("BEGIN; {}", make(10))).await;
    let go_on = async {
        until_it_waits_for(&server.schema, "titles").await;
        other.tries(&format!("{}; COMMIT", make(20))).await
    };
    let token = access_token(1, KEY, (Utc::now(), 5));
    let page = server.ask("GET /catalog/3/adaptations", &token, "");
    let (page, went_on) = tokio::join!(page, go_on);
    assert!(went_on, "the first film is held while the second is made");
    assert_eq!(page.status, 200);
    let page: Value = serde_json::from_slice(&page.body).expect("JSON");
    assert_eq!(page.as_array().map(Vec::len), Some(2), "{page}");
    server.stop().await.remove().await;
}

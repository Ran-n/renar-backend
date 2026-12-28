/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.142840
+ Revised: 	2026/12/28 04:21:26.142840
*/

//! The names of titles in the reader's language, wherever titles are listed.

use renar_fake_service::{Canned, FakeService};
use serde_json::{Value, json};

use super::{read, token};
use crate::around::{catalogues, nobody};
use crate::running::Running;

/// A series and a film account 1 follows and has in a list, both with a name in Galician; and
/// account 2, that follows account 1.
const NAMED: &str = "DELETE FROM media_items; DELETE FROM lists;
    INSERT INTO titles (id, media_type, tmdb_id, title, release_date, total_seasons, created_at, updated_at)
    VALUES (1, 'tv_show', 5, 'Larkhollow', NULL, 1, now(), now()),
        (2, 'film', 6, 'Harbor Lights', '2020-03-04', NULL, now(), now()),
        (3, 'film', 7, 'The Amber Tide', '2900-01-01', NULL, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, runtime_minutes, updated_at)
    VALUES (1, 1, 1, '2020-01-01', 50, now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    SELECT id, 1, id, CASE id WHEN 3 THEN 'want_to_watch' ELSE 'watching' END::watchstatus, 0, false, now(), now() FROM titles WHERE id IN (1, 2, 3);
    INSERT INTO lists (id, user_id, name, created_at, updated_at) VALUES (7, 1, 'Best', now(), now());
    INSERT INTO list_items (list_id, title_id, position, created_at)
        SELECT 7, id, id, now() FROM titles WHERE id IN (1, 2, 3);
    DELETE FROM follows;
    INSERT INTO follows (follower_id, followed_id, created_at) VALUES (2, 1, now());
    INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
    SELECT id, 'details', -1, 'gl', jsonb_build_object('name', name, 'title', name), now()
    FROM (VALUES (1, 'Val da Lavandeira'), (2, 'Luces do Porto'), (3, 'A Marea de Ambar'))
        AS names(id, name);";

const PATHS: [(&str, i32); 6] = [
    ("/upcoming", 1),
    ("/upcoming/history", 1),
    ("/lists/7", 1),
    ("/media/keys", 1),
    ("/feed", 2),
    ("/users/1/media", 2),
];

async fn get(server: &Running, (path, user): (&str, i32)) -> (u16, Value) {
    let answer = server.ask(&format!("GET {path}"), &token(user), "").await;
    (answer.status, read(&answer.body))
}

/// The names in an answer, whatever else it has. A whole entry keeps the stored one beside the one to
/// show.
fn names(answer: &Value) -> Vec<String> {
    let found = ["Larkhollow", "Harbor Lights", "The Amber Tide"];
    let translated = ["Val da Lavandeira", "Luces do Porto", "A Marea de Ambar"];
    let entries = answer.as_array().into_iter().flatten();
    let shown: Vec<&Value> = entries.filter_map(|one| one.get("display_title")).collect();
    let told = if shown.is_empty() {
        answer.to_string()
    } else {
        json!(shown).to_string()
    };
    let told = told.to_lowercase();
    let every = found.into_iter().chain(translated);
    let is_told = |name: &&str| told.contains(&name.to_lowercase());
    every.filter(is_told).map(str::to_owned).collect()
}

#[tokio::test]
async fn every_list_of_titles_can_be_had_in_a_language() {
    let server = Running::beside(nobody(), NAMED).await;
    for call in PATHS {
        let (path, user) = call;
        let (status, plain) = get(&server, call).await;
        let plain = names(&plain);
        assert_eq!(status, 200, "{path}");
        assert!(!plain.is_empty(), "{path}");
        let (_, english) = get(&server, (&format!("{path}?lang=en"), user)).await;
        assert_eq!(names(&english), plain, "{path}");
        let (status, galician) = get(&server, (&format!("{path}?lang=gl"), user)).await;
        let galician = names(&galician);
        assert_eq!((status, galician.len()), (200, plain.len()), "{path}");
        let is_kept = |name: &String| plain.contains(name);
        assert!(!galician.iter().any(is_kept), "{path}: {galician:?}");
        let refused = get(&server, (&format!("{path}?lang=xx"), user)).await;
        assert_eq!(refused.0, 422, "{path}");
    }
    server.stop().await.remove().await;
}

/// How many titles a catalogue was asked for. The server asks it other things as it starts.
fn names_asked(films: &FakeService) -> usize {
    let asked = films.received().into_iter();
    asked.filter(|one| one.path.starts_with("/movie/1")).count()
}

/// A page asks the catalogue for the names of fifteen titles at most, after its answer.
#[tokio::test]
async fn a_long_list_has_only_some_of_its_names_fetched() {
    let many = "INSERT INTO lists (id, user_id, name, created_at, updated_at)
            VALUES (7, 1, 'Long', now(), now());
        INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
            SELECT n, 'film', n, 'T' || n, now(), now() FROM generate_series(1001, 1040) AS n;
        INSERT INTO list_items (list_id, title_id, position, created_at)
            SELECT 7, n, n, now() FROM generate_series(1001, 1040) AS n;";
    let films = FakeService::start(|_| Canned::json(200, &json!({"id": 1, "title": "Un"}))).await;
    let films = films.expect("a service");
    let outside = catalogues((films.address(), films.address()));
    let server = Running::beside(outside, many).await;
    assert_eq!(get(&server, ("/lists/7", 1)).await.0, 200);
    server.settled().await;
    assert_eq!(names_asked(&films), 0, "nobody asked for a language");
    assert_eq!(get(&server, ("/lists/7?lang=gl", 1)).await.0, 200);
    server.settled().await;
    assert_eq!(names_asked(&films), 15);
    server.stop().await.remove().await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.633940
+ Revised: 	2026/12/29 17:07:25.271394
*/

//! Moving house: what one account made is exported, imported into another, and is the same there.

use std::collections::HashMap;
use std::io::Cursor;
use std::time::Duration;

use serde_json::{Value, json};
use sevenz_rust2::{ArchiveReader, Password};

use super::{FULL, OTHER, ask, import, server, token};
use crate::running::Running;

/// What the premium account has. Its two pictures are in the seed, without files.
const MADE: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, original_title, year,
        total_episodes, show_status, page_count, openlibrary_work_id, created_at, updated_at)
    VALUES (1, 'film', 5, 'Heat', 'Heat!', 1995, NULL, NULL, NULL, NULL, now(), now()),
        (2, 'tv_show', 6, 'Dark', NULL, 2017, 26, 'Returning Series', NULL, NULL, now(), now()),
        (3, 'film', NULL, 'By hand', NULL, NULL, NULL, NULL, NULL, NULL, now(), now());
    UPDATE titles SET title_key = 'by hand' WHERE id = 3;
    SELECT setval('titles_id_seq', 10);
    INSERT INTO streaming_providers (id, name) VALUES (8, 'A service');
    INSERT INTO media_items (id, user_id, title_id, status, rating, notes, url, is_favorite,
        current_season, current_episode, episodes_watched, created_at, updated_at, last_watched_at)
    VALUES (1, 2, 1, 'completed', 91, 'loud', 'https://a.example/', true, NULL, NULL, 0,
            '2020-01-01', '2020-01-02', '2020-01-03'),
        (2, 2, 2, 'watching', NULL, NULL, NULL, false, 1, 2, 2, '2020-02-01', '2020-02-02',
            '2020-02-03 10:00:00.5+00'),
        (3, 2, 3, 'want_to_watch', NULL, NULL, NULL, false, NULL, NULL, 0, '2020-03-01',
            '2020-03-02', NULL);
    SELECT setval('media_items_id_seq', 10);
    INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at, date_origin,
        utc_offset_minutes, screen, provider_id)
    VALUES (2, 1, 1, 70, '2020-02-02', 'edited', 60, 'tv', 8),
        (2, 1, 2, NULL, '2020-02-03 10:00:00.5+00', NULL, NULL, NULL, NULL);
    INSERT INTO watch_events (media_item_id, season, episode, rating, watched_at, is_initial,
        date_origin) VALUES (1, NULL, NULL, 91, '2020-01-03', true, 'edited'),
        (2, 1, 1, 70, '2020-02-02', true, NULL), (2, 1, 1, NULL, '2020-02-02 05:00', NULL, 'bulk');
    INSERT INTO season_ratings (media_item_id, season, rating, created_at, updated_at)
    VALUES (2, 1, 80, now(), now());
    UPDATE status_changes SET changed_at = '2020-01-01' WHERE media_item_id = 1;
    INSERT INTO lists (id, user_id, name, created_at, updated_at)
    VALUES (1, 2, 'Best', '2020-04-01', '2020-04-02');
    SELECT setval('lists_id_seq', 10);
    INSERT INTO list_items (list_id, title_id, position, created_at)
    VALUES (1, 2, 0, now()), (1, 1, 1, now());
    INSERT INTO comments (id, user_id, title_id, season, episode, parent_id, text, created_at)
    VALUES (1, 2, 2, 1, 1, NULL, 'a start', '2020-05-01'), (2, 1, NULL, NULL, NULL, 1,
            'someone else''s', '2020-05-02'), (3, 2, NULL, NULL, NULL, 1, 'an answer', '2020-05-03'),
        (4, 2, NULL, NULL, NULL, 2, 'to someone else', '2020-05-04');
    SELECT setval('comments_id_seq', 10);
    INSERT INTO reviews (user_id, title_id, text, rating, created_at, updated_at)
    VALUES (2, 1, 'Grand', 91, '2020-06-01', '2020-06-02');
    INSERT INTO follows (follower_id, followed_id, created_at)
    VALUES (2, 1, now()), (5, 2, now());
    INSERT INTO user_blocks (blocker_id, blocked_id, created_at)
    VALUES (2, 6, '2020-07-01'), (7, 2, now());
    INSERT INTO user_badges (user_id, badge_code, title_id, tier, earned_at)
    VALUES (2, 'made_up', 1, 1, '2020-08-01');
    INSERT INTO login_events (user_id, created_at) VALUES (2, '2020-09-01');
    UPDATE users SET premium_until = '2999-01-01' WHERE id = 3;
    UPDATE users SET shows_leaks = true WHERE id = 2;
    INSERT INTO review_whitelist (user_id, created_at) VALUES (3, now());";

/// Asks for an export and gives the archive once it is ready.
pub(super) async fn exported(server: &Running, user: i32) -> Vec<u8> {
    let (status, told) = ask(server, user, ("POST /export/data", "")).await;
    assert_eq!(status, 202, "{told}");
    loop {
        let (_, told) = ask(server, user, ("GET /export/data/status", "")).await;
        if told["state"] == "ready" {
            break;
        }
        let is_under_way = told["state"] == "queued" || told["state"] == "processing";
        assert!(is_under_way, "{told}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let file = server
        .ask("GET /export/data/download", &token(user), "")
        .await;
    assert_eq!(file.status, 200);
    file.body
}

/// The files of an archive by their names.
pub(super) fn unpacked(archive: &[u8]) -> HashMap<String, Vec<u8>> {
    let archive = Cursor::new(archive.to_vec());
    let mut archive = ArchiveReader::new(archive, Password::empty()).expect("an archive");
    let mut files = HashMap::new();
    let read = archive.for_each_entries(|entry, bytes| {
        let mut content = Vec::new();
        bytes.read_to_end(&mut content)?;
        files.insert(entry.name().to_owned(), content);
        Ok(true)
    });
    read.expect("its files");
    files
}

/// The JSON files of an archive in one object, by their names.
pub(super) fn parts(archive: &[u8]) -> Value {
    let files = unpacked(archive).into_iter();
    let json = files.filter_map(|(name, content)| {
        let name = name.strip_suffix(".json")?.to_owned();
        Some((name, serde_json::from_slice(&content).expect("JSON")))
    });
    Value::Object(json.collect())
}

/// Without what differs by nature: when it was changed here, and the numbers of comments.
fn comparable(mut parts: Value) -> Value {
    for entry in parts["library"].as_array_mut().expect("a library") {
        entry
            .as_object_mut()
            .expect("an entry")
            .remove("updated_at");
    }
    let names = ["library", "lists", "reviews"];
    json!({
        "parts": names.map(|name| parts[name].take()),
        "blocks": parts["social"]["blocked_users"].take(),
        "following": parts["social"]["following"].take(),
    })
}

#[tokio::test]
async fn what_someone_made_is_the_same_in_the_account_it_moves_to() {
    let server = server(MADE).await;
    let archive = exported(&server, FULL).await;
    let done = import(&server, OTHER, &archive).await;
    let all = json!({"library_entries": 3, "episodes": 2, "lists": 1, "list_items": 2,
        "reviews": 1, "comments": 2, "comments_skipped": 1, "follows": 1, "blocks": 1,
        "pictures_skipped": 2});
    assert_eq!(done, all);
    let again = import(&server, OTHER, &archive).await;
    let nothing = json!({"library_skipped": 3, "comments_skipped": 1, "follows_skipped": 1,
        "pictures_skipped": 2});
    assert_eq!(again, nothing, "a second time adds nothing");
    let there = exported(&server, OTHER).await;
    let (before, after) = (comparable(parts(&archive)), comparable(parts(&there)));
    assert_eq!(after, before);
    server.stop().await.remove().await;
}

/// What the files say of the library.
fn check_library(library: &Value, film: &Value) {
    let entry = &library[0];
    for (field, value) in film.as_object().expect("fields") {
        assert_eq!(&entry[field], value);
    }
    assert_eq!(entry["added_at"], "2020-01-01T00:00:00+00:00");
    let by_hand = &library[2];
    assert_eq!(
        (&by_hand["ref"], &by_hand["year"]),
        (&Value::Null, &Value::Null)
    );
    let watch = json!({"season": 1, "episode": 1, "rating": 70,
        "watched_at": "2020-02-02T00:00:00+00:00", "utc_offset_minutes": 60, "date_origin": "edited",
        "screen": "tv", "provider_id": 8, "provider_name": "A service"});
    assert_eq!(library[1]["episode_watches"][0], watch);
}

/// What they say of its owner among the others.
fn check_people(parts: &Value) {
    // An answer says what its thread is about.
    let answer = &parts["comments"][1];
    let fields = ["title", "season", "is_reply", "parent_id"];
    let about = fields.map(|field| answer[field].clone());
    assert_eq!(about, [json!("Dark"), json!(1), json!(true), json!(1)]);
    let social = json!({"following": ["seed_plain"], "followers": ["seed_fresh"],
        "blocked_users": [{"username": "seed_late", "blocked_at": "2020-07-01T00:00:00+00:00"}]});
    assert_eq!(parts["social"], social);
    let logins = json!(["2020-09-01T00:00:00+00:00"]);
    assert_eq!(parts["activity"]["logins"], logins);
    assert_eq!(parts["profile"]["is_premium"], true);
    assert_eq!(parts["profile"]["shows_leaks"], true);
}

#[tokio::test]
async fn an_export_holds_what_its_owner_made() {
    let server = server(MADE).await;
    let parts = parts(&exported(&server, FULL).await);
    let manifest = &parts["manifest"];
    assert_eq!(
        (&manifest["format"], &manifest["version"]),
        (&json!("renar-export"), &json!(3))
    );
    let film = json!({"source": "films", "ref": "5", "title": "Heat", "year": 1995});
    check_library(&parts["library"], &film);
    check_people(&parts);
    let badge = json!({"badge": "made_up", "tier": 1, "earned_at": "2020-08-01T00:00:00+00:00",
        "showcase_position": null, "title": film});
    let badges = json!({"badges": [badge], "daily_streak": null});
    assert_eq!(parts["badges"], badges);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_export_holds_no_secret_and_names_no_supplier() {
    let server = server(MADE).await;
    let files = unpacked(&exported(&server, FULL).await);
    let mut names: Vec<&str> = files.keys().map(String::as_str).collect();
    names.sort_unstable();
    let every = [
        "activity", "badges", "comments", "library", "lists", "manifest", "profile", "reviews",
        "social",
    ];
    assert_eq!(names, every.map(|name| format!("{name}.json")));
    let all: String = files
        .values()
        .map(|file| String::from_utf8_lossy(file).to_lowercase())
        .collect();
    for secret in [
        "$2b$",
        "password_hash",
        "someone else's",
        "tmdb",
        "openlibrary",
        "seed_leaving",
    ] {
        assert!(!all.contains(secret), "{secret}");
    }
    server.stop().await.remove().await;
}

/// Exports stay good when the server changes: this one is packed as the Python server did it,
/// with another filter and everything in one block (`rust/scripts/python_export.py`).
#[tokio::test]
async fn an_export_of_the_python_server_is_taken() {
    let server = server("SELECT setval('images_id_seq', 10);").await;
    let file = include_bytes!("python_export.7z");
    let done = import(&server, FULL, file).await;
    let all = json!({"library_entries": 1, "lists": 1, "list_items": 1, "comments": 2,
        "pictures": 1});
    assert_eq!(done, all);
    // Its picture is in the next export too, under the name the entry gives.
    let archive = exported(&server, FULL).await;
    let poster = parts(&archive)["library"][0]["poster"].clone();
    let name = poster.as_str().expect("a name");
    let files = unpacked(&archive);
    assert!(files[name].starts_with(b"\xff\xd8"), "{name} is a JPEG");
    let schema = server.stop().await;
    let entry = "SELECT title || ' ' || notes FROM media_items JOIN titles ON titles.id = title_id
        WHERE custom_poster_image_id > 10";
    assert_eq!(schema.lines(entry).await, ["Heat Paseniño, 静か"]);
    schema.remove().await;
}

/// A series that only `TheTVDB` knows is told by its number there, so that it isn't taken for one of the
/// same name.
#[tokio::test]
async fn a_series_of_the_other_catalogue_moves_with_its_number() {
    let first = "INSERT INTO titles (id, media_type, tmdb_id, tvdb_id, title, created_at, updated_at)
        VALUES (1, 'tv_show', NULL, 200, 'Dark', now(), now()),
            (2, 'tv_show', 6, 201, 'Dark', now(), now()), (3, 'film', 7, NULL, 'Heat', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite, created_at,
            updated_at) SELECT 2, id, 'watching', 0, false, now(), now() FROM titles WHERE id < 4;";
    let server = server(first).await;
    let archive = exported(&server, FULL).await;
    let library = parts(&archive)["library"].take();
    let rows = library.as_array().expect("a library").iter();
    let mut told: Vec<String> = rows
        .map(|row| format!("{} {:?}", row["ref"], row.get("other_ref")))
        .collect();
    told.sort_unstable();
    let numbers = [
        r#""6" Some(String("201"))"#,
        r#""7" None"#,
        r#"null Some(String("200"))"#,
    ];
    assert_eq!(told, numbers);
    let done = import(&server, OTHER, &archive).await;
    // The account's two pictures are in the seed, without files.
    let all = json!({"library_entries": 3, "pictures_skipped": 2});
    assert_eq!(done, all);
    let schema = server.stop().await;
    let titles = "SELECT user_id || ' ' || string_agg(title_id::text, ' ' ORDER BY title_id)
        FROM media_items GROUP BY user_id ORDER BY user_id";
    assert_eq!(schema.lines(titles).await, ["2 1 2 3", "3 1 2 3"]);
    schema.remove().await;
}

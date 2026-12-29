/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 06:30:08.911507
+ Revised: 	2026/12/29 10:16:50.897371
*/

//! Files that nothing in the database leads to any more: that a caller who hangs up leaves none, that
//! two changes at once don't, and that the upkeep finds those a stopped server left.

use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::extract::Request;
use chrono::Utc;
use data_encoding::BASE64;
use image::{DynamicImage, ImageFormat, RgbImage};
use renar_api_panel::{Acting, Actor, Ruling};
use renar_api_shared::App;
use renar_model_auth::{access_token, email_hash};
use renar_test_database::Session;
use serde_json::json;
use tokio::time::timeout;

use crate::around::nobody;
use crate::held::{until_it_waits_for, until_two_wait};
use crate::inside::Inside;
use crate::running::KEY;
use crate::upkeep::bench::Bench;

const FROM: &str = "203.0.113.9";
const PROFILE: &str = "/auth/profile";
const ACCOUNT_HELD: &str = "BEGIN; SELECT FROM users WHERE id = 1 FOR UPDATE";
const ENTRY_HELD: &str = "BEGIN; SELECT FROM media_items WHERE id = 1 FOR UPDATE";
const PICTURES: &str = "SELECT count(*)::text FROM images";
/// A premium account's entry, with a poster of its own.
const ENTRY: &str = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 1;
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', now(), now());
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
        VALUES (1, 1, 1, 'watching', 0, false, now(), now());";

fn picture(shade: u8) -> String {
    let mut bytes = Cursor::new(Vec::new());
    let picture = RgbImage::from_pixel(20, 30, image::Rgb([shade, 30, 30]));
    let written = DynamicImage::from(picture).write_to(&mut bytes, ImageFormat::Png);
    written.expect("a picture");
    BASE64.encode(&bytes.into_inner())
}

/// A request of the first account.
fn request((method, path): (&str, &str), body: &serde_json::Value) -> Request {
    let token = access_token(1, KEY, (Utc::now(), 5));
    let request = Request::builder().method(method).uri(path);
    let request = request
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
    let request = request.body(Body::from(body.to_string()));
    request.expect("a request")
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let paths = read.map(|entry| entry.expect("an entry").path());
    let below = |path: PathBuf| {
        if path.is_dir() {
            files_in(&path)
        } else {
            vec![path]
        }
    };
    paths.flat_map(below).collect()
}

fn pictures_of(app: &App) -> usize {
    files_in(&app.settings.media_dir.join("images")).len()
}

/// Asks, hangs up once the server waits for a row of `table` that `held` has, and lets go of that.
async fn hang_up(inside: &Inside, asked: Request, (table, mut held): (&str, Session)) {
    let schema = &inside.bench.schema;
    {
        let mut answer = pin!(inside.ask(FROM, asked));
        tokio::select! {
            _ = &mut answer => panic!("it is answered while the row is held"),
            () = until_it_waits_for(schema, table) => {}
        }
    }
    assert!(held.tries("COMMIT").await, "the row is let go");
    inside.bench.app.settled().await;
}

/// The first request of a session writes that it is used, which would wait for the account too.
async fn begin_session(inside: &Inside) {
    let me = request(("GET", "/auth/me"), &json!(null));
    assert_eq!(inside.ask(FROM, me).await.status(), 200);
}

#[tokio::test]
async fn a_caller_who_hangs_up_leaves_no_profile_picture_behind() {
    let inside = Inside::new(nobody(), "").await;
    let bench = &inside.bench;
    begin_session(&inside).await;
    for shade in [10, 200] {
        let held = bench.schema.stay(ACCOUNT_HELD).await;
        let change = json!({ "avatar_b64": picture(shade) });
        let change = request(("PATCH", PROFILE), &change);
        hang_up(&inside, change, ("users", held)).await;
        bench.has(PICTURES, &["1"]).await;
        assert_eq!(pictures_of(&bench.app), 1, "one file for the one picture");
    }
    let hung = "SELECT (avatar_id = (SELECT id FROM images))::text FROM users WHERE id = 1";
    bench.has(hung, &["true"]).await;
    inside.bench.end().await;
}

#[tokio::test]
async fn a_caller_who_hangs_up_leaves_no_poster_or_still_behind() {
    let inside = Inside::new(nobody(), ENTRY).await;
    let bench = &inside.bench;
    begin_session(&inside).await;
    for (count, path) in [(1, "/media/1/poster"), (2, "/media/1/episodes/1/1/still")] {
        for shade in [10, 200] {
            let held = bench.schema.stay(ENTRY_HELD).await;
            let change = json!({ "image_b64": picture(shade + count) });
            let change = request(("PUT", path), &change);
            hang_up(&inside, change, ("media_items", held)).await;
            bench.has(PICTURES, &[&count.to_string()]).await;
            assert_eq!(pictures_of(&bench.app), usize::from(count), "{path}");
        }
    }
    inside.bench.end().await;
}

/// Both begin while the account has no picture. The second takes down what the first hung up.
#[tokio::test]
async fn of_two_pictures_at_once_one_stays() {
    let inside = Inside::new(nobody(), "").await;
    let bench = &inside.bench;
    begin_session(&inside).await;
    let mut held = bench.schema.stay(ACCOUNT_HELD).await;
    let ask = |shade| {
        let change = json!({ "avatar_b64": picture(shade) });
        inside.ask(FROM, request(("PATCH", PROFILE), &change))
    };
    let let_go = async {
        until_two_wait(&bench.schema).await;
        assert!(held.tries("COMMIT").await, "the row is let go");
    };
    let (one, two, ()) = tokio::join!(ask(10), ask(200), let_go);
    assert_eq!(one.status(), 200);
    assert_eq!(two.status(), 200);
    bench.has(PICTURES, &["1"]).await;
    assert_eq!(pictures_of(&bench.app), 1);
    inside.bench.end().await;
}

/// The day's codes are counted before the picture is on the disk.
#[tokio::test]
async fn a_change_refused_for_its_code_stores_no_picture() {
    let hash = data_encoding::HEXLOWER.encode(&email_hash("new@example.org"));
    let mailed = format!(
        "INSERT INTO email_confirmation_codes
            (user_id, code_hash, purpose, created_at, expires_at, consumed_at, address_hash)
        SELECT 1, 'x', 'register', now() - interval '1 hour', now(), now(), '\\x{hash}'
        FROM generate_series(1, 8)"
    );
    let inside = Inside::new(nobody(), &mailed).await;
    let hash = inside.bench.app.hasher.hash("made up").expect("a hash");
    let known = format!("UPDATE users SET password_hash = '{hash}' WHERE id = 1");
    inside.bench.schema.run(&known).await;
    let change = json!({ "avatar_b64": picture(10), "email": "new@example.org",
        "current_password": "made up" });
    let answer = inside.ask(FROM, request(("PATCH", PROFILE), &change)).await;
    assert_eq!(answer.status(), 429);
    assert_eq!(pictures_of(&inside.bench.app), 0);
    inside.bench.end().await;
}

fn write_export(app: &App, name: &str, age: Duration) -> PathBuf {
    let folder = app.settings.media_dir.join("exports");
    fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(name);
    fs::write(&path, b"an export").expect("it is written");
    let file = File::options().write(true).open(&path).expect("a file");
    file.set_modified(SystemTime::now() - age).expect("its age");
    path
}

/// Whoever closes the page during a deletion in the panel stops nothing of it.
#[tokio::test]
async fn a_deletion_in_the_panel_goes_on_when_the_page_is_closed() {
    let bench = Bench::new(nobody(), "").await;
    let kept = bench.app.pictures.store(b"a picture").expect("it is kept");
    let hung = format!(
        "INSERT INTO images (id, hash, size_bytes, created_at) VALUES (1, '{kept}', 9, now());
        UPDATE users SET avatar_id = 1 WHERE id = 1;
        INSERT INTO export_jobs (user_id, queued_at, finished, completed_at)
            VALUES (1, now(), true, now());"
    );
    bench.schema.run(&hung).await;
    let export = write_export(&bench.app, "1.7z", Duration::ZERO);
    let mut held = bench.schema.stay(ACCOUNT_HELD).await;
    {
        let who = Actor {
            id: Some(2),
            name: "bea",
        };
        let acting = Acting {
            app: &bench.app,
            who,
        };
        let ruling = Ruling {
            reason: String::new(),
            details: String::new(),
        };
        let deletion = acting.delete_account(1, &ruling);
        let closed = timeout(Duration::from_millis(200), deletion).await;
        assert!(closed.is_err(), "it waits for the account");
    }
    assert!(held.tries("COMMIT").await, "the account is let go");
    bench.app.settled().await;
    let left = "SELECT username FROM users ORDER BY id";
    bench.has(left, &["bea", "cai", "dan"]).await;
    assert!(!export.exists(), "the export stays behind");
    assert_eq!(pictures_of(&bench.app), 0);
    bench.end().await;
}

#[tokio::test]
async fn an_export_file_that_no_export_has_goes() {
    let jobs = "INSERT INTO export_jobs (user_id, queued_at, finished) VALUES (1, now(), false);";
    let bench = Bench::new(nobody(), jobs).await;
    let hours = |hours| Duration::from_hours(hours);
    // One whose export is asked for again, two without one, and what isn't an export.
    let old = ["1.7z", "2.7z", "900.7z", "notes.7z", "900.txt"];
    let old = old.map(|name| write_export(&bench.app, name, hours(2)));
    let new = write_export(&bench.app, "3.7z", Duration::ZERO);
    let turn = bench.turn("export_cleanup").await;
    assert_eq!(turn, "ok: 0 exports purged, 2 files without one deleted");
    let left = old.map(|path| path.exists());
    assert_eq!(left, [true, false, false, true, true]);
    assert!(new.exists(), "it may be being made");
    bench.end().await;
}

const NOTHING: &str = "ok: 0 titles and 0 people deleted, ";

#[tokio::test]
async fn pictures_that_were_left_behind_are_found() {
    let bench = Bench::new(nobody(), "").await;
    let store = |bytes: &[u8]| bench.app.pictures.store(bytes).expect("it is kept");
    let [hung, unhung, unknown, coming] =
        [b"hung", b"left", b"lost", b"come"].map(|bytes| store(bytes));
    let rows = format!(
        "INSERT INTO images (id, hash, size_bytes, created_at)
            VALUES (1, '{hung}', 4, now()), (2, '{unhung}', 4, now());
        UPDATE users SET background_id = 1 WHERE id = 1;
        SELECT setval('images_id_seq', 10);"
    );
    // Without a single picture it is another database than the files are of.
    let turn = bench.turn("title_gc").await;
    let none = "0 pictures that hung nowhere and 0 files without one";
    assert_eq!(turn, format!("{NOTHING}{none}"));
    assert_eq!(pictures_of(&bench.app), 4);
    bench.schema.run(&rows).await;
    // Somebody stores one right now: its row isn't there to be seen.
    let mut storing = bench.app.database.begin().await.expect("a transaction");
    storing.hold_picture(&coming).await.expect("its lock");
    let row = storing.picture_row((&coming, 4), None).await;
    row.expect("a row");
    let turn = bench.turn("title_gc").await;
    let two = "1 pictures that hung nowhere and 1 files without one";
    assert_eq!(turn, format!("{NOTHING}{two}"));
    let is_there = |hash: &String| bench.app.pictures.path(hash).exists();
    let left = [&hung, &unhung, &unknown, &coming].map(is_there);
    assert_eq!(left, [true, false, false, true]);
    storing.commit().await.expect("it is stored");
    bench.has("SELECT count(*)::text FROM images", &["2"]).await;
    bench.end().await;
}

const API_TOKEN: &str = "an-invented-token-of-the-panel-0123456789";
const APP: &[u8] = b"PK\x03\x04an invented package of an app";

/// A request of the script that publishes releases.
fn scripted(path: &str, kind: &str, body: Vec<u8>) -> Request {
    let request = Request::post(path)
        .header("authorization", format!("Bearer {API_TOKEN}"))
        .header("content-type", kind)
        .header("content-length", body.len());
    request.body(Body::from(body)).expect("a request")
}

fn upload() -> Request {
    let mut body = Vec::new();
    for (name, value) in [("platform", "android-arm64-v8a"), ("version", "1.0.0")] {
        let part =
            format!("--edge\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
        body.extend(part.bytes());
    }
    let file = "--edge\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\n\r\n";
    body.extend(file.bytes());
    body.extend_from_slice(APP);
    body.extend(b"\r\n--edge--\r\n");
    scripted(
        "/admin/app-releases",
        "multipart/form-data; boundary=edge",
        body,
    )
}

/// Whoever publishes hangs up while the row waits for another of the same version, which then isn't made; and
/// whoever deletes, while somebody has the row.
#[tokio::test]
async fn a_caller_who_hangs_up_leaves_no_release_half_done() {
    let given = [("ADMIN_API_TOKEN", API_TOKEN)];
    let inside = Inside::given(nobody(), "", &given).await;
    let bench = &inside.bench;
    let count = "SELECT count(*)::text FROM app_releases";
    let folder = bench.app.settings.media_dir.join("app-releases");
    let twin = "BEGIN; INSERT INTO app_releases
            (platform, version, blake3, sha256, size_bytes, uploaded_at)
        VALUES ('android-arm64-v8a', '1.0.0', 'x', 'x', 1, now());
        DELETE FROM app_releases";
    let held = bench.schema.stay(twin).await;
    hang_up(&inside, upload(), ("app_releases", held)).await;
    bench.has(count, &["1"]).await;
    assert_eq!(files_in(&folder).len(), 1, "the release and no part of it");
    let id = &bench
        .schema
        .lines("SELECT id::text FROM app_releases")
        .await[0];
    let row = "BEGIN; SELECT FROM app_releases FOR UPDATE";
    let held = bench.schema.stay(row).await;
    let path = format!("/admin/app-releases/{id}/delete");
    let remove = scripted(&path, "application/x-www-form-urlencoded", Vec::new());
    hang_up(&inside, remove, ("app_releases", held)).await;
    bench.has(count, &["0"]).await;
    assert_eq!(files_in(&folder).len(), 0);
    inside.bench.end().await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.207552
+ Revised: 	2026/12/28 04:24:43.019132
*/

//! How much an import takes and how long, what it does when a catalogue is silent, and what the apps
//! of its owner hear of it.

use std::collections::HashSet;
use std::time::Duration;

use renar_fake_service::{Canned, FakeService};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use super::tv_time::{films, series, tv_time};
use super::{PLAIN, ask, ended, import, renar, run, send, server, token};
use crate::around::catalogues;
use crate::running::Running;

const NOBODY: &str = "http://127.0.0.1:9";
const SOON: Duration = Duration::from_secs(20);

fn film(name: &str, more: &Value) -> Value {
    let mut row = json!({"source": "films", "ref": null, "title": name, "status": "completed"});
    let fields = more.as_object().expect("fields").clone();
    row.as_object_mut().expect("a film").extend(fields);
    row
}

/// The refusal comes before anything of the file is written, its settings too.
#[tokio::test]
async fn a_file_with_more_than_anyone_has_is_refused_whole() {
    let server = server("DELETE FROM media_items;").await;
    let titles = "This file has too many titles to import: 100,000 is the most.";
    let comments = "This file has too many comments to import: 20,000 is the most.";
    let profile = json!({"language": "gl"});
    let rows: Vec<String> = (1..=100_001)
        .map(|id| format!("{id},Show {id},0"))
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    for (file, why) in [
        (
            renar(&json!({"profile": profile, "library": vec![json!({}); 100_001]})),
            titles,
        ),
        (
            renar(&json!({"profile": profile, "comments": vec![json!({}); 20_001]})),
            comments,
        ),
        (tv_time(&[series(&rows)]), titles),
    ] {
        let told = run(&server, PLAIN, &file).await;
        assert_eq!(
            (&told["stage"], &told["error"]),
            (&json!("Failed"), &json!(why))
        );
    }
    let schema = server.stop().await;
    let written = "SELECT (SELECT count(*) FROM media_items) || ' ' || (language = 'gl')
        FROM users WHERE id = 1";
    assert_eq!(schema.lines(written).await, ["0 false"]);
    schema.remove().await;
}

/// The different things of a kind a catalogue was asked for. It is asked for each several times, and
/// for others as the server starts.
fn questions(service: &FakeService, kind: &str) -> HashSet<String> {
    let received = service.received().into_iter();
    received
        .filter(|asked| asked.path.starts_with(kind))
        .map(|asked| format!("{} {}", asked.path, asked.asked("query")))
        .collect()
}

#[tokio::test]
async fn a_silent_catalogue_isnt_asked_about_every_row() {
    let silent = || FakeService::start(|_| Canned::json(500, &json!({})));
    let films_at = silent().await.expect("a service");
    let books_at = silent().await.expect("a service");
    let outside = catalogues((films_at.address(), books_at.address()));
    let server = Running::beside(outside, "DELETE FROM media_items;").await;
    let film = |id: usize| film(&format!("Film {id}"), &json!({"ref": id.to_string()}));
    let book = |id: usize| {
        json!({"source": "books", "ref": format!("OL{id}W"), "title": format!("Book {id}"),
            "status": "completed"})
    };
    let rows: Vec<Value> = (1..=9).map(film).chain((1..=9).map(book)).collect();
    let done = import(&server, PLAIN, &renar(&json!({ "library": rows }))).await;
    assert_eq!(done["library_entries"], json!(18), "{done}");
    assert_eq!(questions(&films_at, "/movie/").len(), 3);
    assert_eq!(questions(&books_at, "/works/").len(), 3);
    // Eight rows of one of TV Time's are looked up side by side.
    let rows: Vec<String> = (10..=60)
        .map(|id| format!("Film {id},watch,,,2020-01-01 10:00:00,u{id}"))
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let done = import(&server, PLAIN, &tv_time(&[films(&rows)])).await;
    assert_eq!(done["movies"], json!(51), "{done}");
    let asked = questions(&films_at, "/search/").len();
    assert!((3..20).contains(&asked), "{asked} questions");
    server.stop().await.remove().await;
}

/// A stream of the account's live events, once it is open.
async fn events(server: &Running, user: i32) -> tokio::net::TcpStream {
    let request = format!(
        "GET /events HTTP/1.1\r\nHost: renar.test\r\nAuthorization: Bearer {}\r\n\r\n",
        token(user)
    );
    let mut stream = server.connect(request.as_bytes()).await;
    heard(&mut stream, "\r\n\r\n").await;
    stream
}

/// What comes until it holds this.
async fn heard(stream: &mut tokio::net::TcpStream, wanted: &str) -> String {
    let mut got = Vec::new();
    let listen = async {
        while !String::from_utf8_lossy(&got).contains(wanted) {
            let read = stream.read_buf(&mut got).await.expect("it reads");
            assert_ne!(read, 0, "it closed before {wanted}");
        }
    };
    let in_time = tokio::time::timeout(SOON, listen).await;
    in_time.expect("it is heard");
    String::from_utf8_lossy(&got).into_owned()
}

const REFUSED_LISTS: &str =
    "CREATE FUNCTION fail_now() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
        RAISE EXCEPTION 'made up'; END; $$;
    CREATE TRIGGER fail_now BEFORE INSERT ON lists FOR EACH ROW EXECUTE FUNCTION fail_now();";

#[tokio::test]
async fn the_other_apps_of_the_account_hear_of_an_import_that_failed_halfway_too() {
    let server = server(REFUSED_LISTS).await;
    let mut stream = events(&server, PLAIN).await;
    let file = renar(&json!({"profile": {"language": "pt"}, "library": [film("Ran", &json!({}))]}));
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["library_entries"], json!(1), "{done}");
    let got = heard(&mut stream, "event: library_changed").await;
    assert!(got.contains("event: settings_changed"), "{got}");
    // Nothing of the profile is another now, and the lists can't be written.
    let more = json!({"profile": {"language": "pt"}, "library": [film("Heat", &json!({}))],
        "lists": [{"name": "Best", "items": []}]});
    let told = run(&server, PLAIN, &renar(&more)).await;
    assert_eq!(told["stage"], json!("Failed"));
    let got = heard(&mut stream, "event: library_changed").await;
    assert!(!got.contains("event: settings_changed"), "{got}");
    drop(stream);
    server.stop().await.remove().await;
}

/// The caller may hang up while that is written: nothing would end the import then.
#[tokio::test]
async fn an_upload_is_answered_before_its_start_is_written_down() {
    let server = server("").await;
    let holder = server
        .schema
        .stay("BEGIN; LOCK TABLE import_jobs IN ACCESS EXCLUSIVE MODE")
        .await;
    let file = renar(&json!({"library": [film("Ran", &json!({}))]}));
    let sent = tokio::time::timeout(SOON, send(&server, PLAIN, &file)).await;
    assert_eq!(sent.expect("it waits for nothing").0, 202);
    drop(holder);
    let told = ended(&server, PLAIN).await;
    assert_eq!(told["error"], Value::Null, "{told}");
    server.stop().await.remove().await;
}

/// What an import has written stays when its time is up, and is as it would be after a whole one.
#[tokio::test]
async fn an_import_that_takes_too_long_stops_and_keeps_what_it_did() {
    let slow = |asked: &renar_fake_service::Received| {
        let none = Canned::json(404, &json!({}));
        if asked.path == "/movie/2" {
            none.after(Duration::from_secs(10))
        } else {
            none
        }
    };
    let films_at = FakeService::start(slow).await.expect("a service");
    let outside = catalogues((films_at.address(), NOBODY));
    let server = Running::beside(outside, "DELETE FROM media_items;").await;
    let seen = json!({"ref": "1", "watch_events": [
        {"watched_at": "2020-02-03T10:00:00Z", "is_first_watch": true}]});
    let file = renar(&json!({"library": [film("One", &seen), film("Two", &json!({"ref": "2"}))]}));
    assert_eq!(send(&server, PLAIN, &file).await.0, 202);
    let until_asked = async {
        while !films_at
            .received()
            .iter()
            .any(|asked| asked.path == "/movie/2")
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let asked = tokio::time::timeout(SOON, until_asked).await;
    asked.expect("the second film is asked for");
    super::claims::later(Duration::from_hours(6)).await;
    let told = ended(&server, PLAIN).await;
    let why = "The import took too long and was stopped. What it had imported by then is kept.";
    assert_eq!(told["error"], json!(why));
    assert_eq!(told["summary"]["library_entries"], json!(1));
    let schema = server.stop().await;
    let kept = "SELECT title || ' ' || last_watched_at::date FROM media_items
        JOIN titles ON titles.id = title_id";
    assert_eq!(schema.lines(kept).await, ["One 2020-02-03"]);
    schema.remove().await;
}

/// The last of 250 comments can't be written: the first 200 are kept, and the next import adds the
/// rest.
#[tokio::test]
async fn comments_are_kept_some_at_a_time() {
    let refused = "DELETE FROM comments;
        CREATE FUNCTION fail_now() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            RAISE EXCEPTION 'made up'; END; $$;
        CREATE TRIGGER fail_now BEFORE INSERT ON comments FOR EACH ROW WHEN (new.text = 'Part 250')
            EXECUTE FUNCTION fail_now();";
    let server = server(refused).await;
    let comment = |id: usize| {
        let mut row = film("Ran", &json!({"id": id, "text": format!("Part {id}")}));
        if id > 100 {
            row["parent_id"] = json!(id - 100);
        }
        row
    };
    let file = renar(&json!({"comments": (1..=250).map(comment).collect::<Vec<_>>()}));
    let told = run(&server, PLAIN, &file).await;
    assert_eq!(
        (&told["stage"], &told["summary"]["comments"]),
        (&json!("Failed"), &json!(200))
    );
    let kept = "SELECT count(*) || ' ' || count(parent_id) FROM comments";
    assert_eq!(server.schema.lines(kept).await, ["200 100"]);
    server.schema.run("DROP TRIGGER fail_now ON comments").await;
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["comments"], json!(50), "{done}");
    assert_eq!(server.schema.lines(kept).await, ["250 150"]);
    let (status, _) = ask(&server, PLAIN, ("GET /import/status", "")).await;
    assert_eq!(status, 200);
    server.stop().await.remove().await;
}

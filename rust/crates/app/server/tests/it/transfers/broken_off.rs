/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 10:02:07.644571
+ Revised: 	2026/12/28 11:06:14.608730
*/

//! An import that ends before its file does: what it wrote is right as it is, and the next import of
//! the same file adds the rest and mends what an older version left.

use std::time::Duration;

use renar_fake_service::FakeService;
use serde_json::{Value, json};

use super::meetings::until_it_waits_for;
use super::tv_time::{answer, beside, episodes, films, series, tv_time};
use super::{PLAIN, ended, import, renar, run, send, server};

const ENTRIES: &str = "SELECT concat_ws('|', title, status, episodes_watched, current_season,
        current_episode, (last_watched_at AT TIME ZONE 'UTC')::date)
    FROM media_items JOIN titles ON titles.id = title_id WHERE user_id = 1 ORDER BY title";
/// Series that are over, and two that go on.
const TITLES: &str =
    "INSERT INTO titles (id, media_type, tmdb_id, title, total_episodes, show_status,
        created_at, updated_at)
    VALUES (1, 'tv_show', 1, 'A ended', 2, 'Ended', now(), now()),
        (2, 'tv_show', 2, 'B airing', 5, 'Returning Series', now(), now()),
        (3, 'tv_show', 3, 'C ended', 2, 'Ended', now(), now()),
        (4, 'tv_show', 4, 'D ended', 2, 'Ended', now(), now()),
        (5, 'tv_show', 5, 'E typed in', 9, 'Ended', now(), now()),
        (6, 'tv_show', 6, 'F awaited', 9, 'Returning Series', now(), now()),
        (7, 'tv_show', 7, 'G typed in', 9, 'Ended', now(), now());
    SELECT setval('titles_id_seq', 10);";

/// A row of the series with this number, of which that many episodes were watched.
fn seen(number: i32, status: &str, count: i32) -> Value {
    let watches: Vec<Value> = (1..=count)
        .map(
            |n| json!({"season": 1, "episode": n, "watched_at": format!("2020-01-0{n}T10:00:00Z")}),
        )
        .collect();
    json!({"source": "series", "ref": number.to_string(), "title": format!("Title {number}"),
        "status": status, "episode_watches": watches})
}

/// Has the first row of a table that fits fail, and none after it: a sequence keeps its number when
/// what asked for it is undone.
fn failing_once(table: &str, (event, when): (&str, &str)) -> String {
    format!(
        "CREATE SEQUENCE failures;
        CREATE FUNCTION fail_once() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            IF nextval('failures') = 1 THEN RAISE EXCEPTION 'made up'; END IF; RETURN NEW; END; $$;
        CREATE TRIGGER fail_once BEFORE {event} ON {table} FOR EACH ROW WHEN ({when})
            EXECUTE FUNCTION fail_once();"
    )
}

/// Somebody makes title 9 and doesn't finish.
const MAKING: &str =
    "BEGIN; INSERT INTO titles (media_type, tmdb_id, title, created_at, updated_at)
    VALUES ('tv_show', 9, 'Z', now(), now())";

/// So a server that stops there leaves nothing to put right.
#[tokio::test]
async fn each_entry_is_right_before_the_next_row_is_looked_at() {
    let server = server(TITLES).await;
    let making = server.schema.stay(MAKING).await;
    let heat = json!({"source": "films", "ref": null, "title": "F film", "status": "completed",
        "watch_events": [{"watched_at": "2020-03-04T10:00:00Z", "is_first_watch": true}]});
    let rows = [
        seen(1, "watching", 2),
        seen(2, "completed", 1),
        heat,
        seen(9, "watching", 1),
    ];
    let file = renar(&json!({ "library": rows }));
    assert_eq!(send(&server, PLAIN, &file).await.0, 202);
    until_it_waits_for(&server.schema, "titles").await;
    let right = [
        "A ended|completed|2|1|2|2020-01-02",
        "B airing|watching|1|1|1|2020-01-01",
        "F film|completed|0|2020-03-04",
    ];
    assert_eq!(server.schema.lines(ENTRIES).await, right);
    let dated = "SELECT count(changed_at)::text FROM status_changes";
    assert_eq!(server.schema.lines(dated).await, ["0"]);
    drop(making);
    assert_eq!(ended(&server, PLAIN).await["error"], Value::Null);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_import_that_fails_halfway_is_right_and_the_next_one_adds_the_rest() {
    let fails = failing_once("titles", ("INSERT", "new.tmdb_id = 9"));
    let server = server(&format!("{TITLES}{fails}")).await;
    let rows = [
        seen(1, "watching", 2),
        seen(9, "watching", 1),
        seen(3, "watching", 1),
    ];
    let file = renar(&json!({ "library": rows }));
    let told = run(&server, PLAIN, &file).await;
    assert_eq!(told["stage"], json!("Failed"));
    let first = "A ended|completed|2|1|2|2020-01-02";
    assert_eq!(server.schema.lines(ENTRIES).await, [first]);
    let done = import(&server, PLAIN, &file).await;
    let rest = json!({"library_entries": 2, "library_skipped": 1, "episodes": 2});
    assert_eq!(done, rest);
    let all = [
        first,
        "C ended|watching|1|1|1|2020-01-01",
        "Title 9|watching|1|1|1|2020-01-01",
    ];
    assert_eq!(server.schema.lines(ENTRIES).await, all);
    server.stop().await.remove().await;
}

/// What an older version left when it was interrupted: 1 and 2 as their rows were written, 3 paused and
/// 4 planned again by their owner since, 5 with a count its owner typed in, 6 finished by its owner,
/// with seasons still to be marked, and 7 with two episodes marked and a higher count typed in.
const LEFT: &str = "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched,
        is_favorite, created_at, updated_at)
    VALUES (1, 1, 1, 'watching', 0, false, now(), now()), (2, 1, 2, 'completed', 0, false, now(), now()),
        (3, 1, 3, 'paused', 0, false, now(), now()), (4, 1, 4, 'want_to_watch', 0, false, now(), now()),
        (5, 1, 5, 'watching', 7, false, now(), now()), (6, 1, 6, 'completed', 0, false, now(), now()),
        (7, 1, 7, 'watching', 5, false, now(), now());
    SELECT setval('media_items_id_seq', 10);
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        SELECT entry, 1, n, '2020-01-01 10:00Z'::timestamptz + (n - 1) * interval '1 day'
        FROM unnest('{1,3,4,7}'::int[]) entry, generate_series(1, 2) n;
    INSERT INTO late_seasons (media_item_id, watched_at) VALUES (6, now());";

#[tokio::test]
async fn an_import_mends_what_an_interrupted_one_left() {
    let server = server(&format!("{TITLES}{LEFT}")).await;
    let rows = [
        seen(1, "watching", 2),
        seen(2, "completed", 0),
        seen(3, "watching", 2),
        seen(4, "watching", 2),
        seen(5, "watching", 0),
        seen(6, "completed", 0),
        seen(7, "watching", 2),
    ];
    let file = renar(&json!({ "library": rows }));
    let done = import(&server, PLAIN, &file).await;
    let mended = [
        "A ended|completed|2|1|2|2020-01-02",
        "B airing|watching|0",
        "C ended|paused|2|1|2|2020-01-02",
        "D ended|want_to_watch|2|1|2|2020-01-02",
        "E typed in|watching|7",
        "F awaited|completed|0",
        "G typed in|watching|5|2020-01-02",
    ];
    assert_eq!(server.schema.lines(ENTRIES).await, mended);
    assert_eq!(done, json!({"library_updated": 4, "library_skipped": 3}));
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"library_skipped": 7}));
    assert_eq!(server.schema.lines(ENTRIES).await, mended);
    server.stop().await.remove().await;
}

/// The account is banned while its second title is made. A date that an older version left out is put
/// right all the same: the account may be let in again.
#[tokio::test]
async fn a_ban_leaves_the_dates_right() {
    let server = server(&format!("{TITLES}{LEFT}")).await;
    let hold = "BEGIN; SELECT FROM media_items WHERE id = 5 FOR UPDATE";
    let holder = server.schema.stay(hold).await;
    let rows = [seen(5, "watching", 0), seen(1, "watching", 2)];
    let file = renar(&json!({ "library": rows }));
    assert_eq!(send(&server, PLAIN, &file).await.0, 202);
    until_it_waits_for(&server.schema, "media_items").await;
    let ban = "UPDATE users SET banned = true WHERE id = 1";
    server.schema.run(ban).await;
    drop(holder);
    let of_the_import = "SELECT error FROM import_jobs WHERE finished";
    let until_ended = async {
        while server.schema.lines(of_the_import).await.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        server.schema.lines(of_the_import).await
    };
    let told = tokio::time::timeout(Duration::from_secs(30), until_ended).await;
    assert_eq!(told.expect("it ends"), ["This account has been banned."]);
    let dates = "SELECT id || ' ' || (last_watched_at AT TIME ZONE 'UTC')::date FROM media_items
        WHERE last_watched_at IS NOT NULL ORDER BY id";
    let right = [1, 3, 4, 7].map(|id| format!("{id} 2020-01-02"));
    assert_eq!(server.schema.lines(dates).await, right);
    server.stop().await.remove().await;
}

/// A planned film that was graded: what holds the grade becomes its watch, together with its status.
#[tokio::test]
async fn a_film_of_tv_times_is_finished_and_dated_at_once() {
    let fails = failing_once("watch_events", ("UPDATE", "new.date_origin = 'imported'"));
    let graded = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
            VALUES (1, 'film', 951, 'Ran', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, rating,
            created_at, updated_at) VALUES (1, 1, 1, 'want_to_watch', 0, false, 80, now(), now());
        INSERT INTO watch_events (media_item_id, watched_at, rating, is_initial)
            VALUES (1, now(), 80, true);";
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, &format!("{graded}{fails}")).await;
    let file = tv_time(&[films(&["Ran,watch,,,2020-01-01 10:00:00,a"])]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["errors"], json!(1), "{done}");
    let entry =
        "SELECT concat_ws('|', status, (watched_at AT TIME ZONE 'UTC')::date = '2020-01-01')
        FROM media_items JOIN watch_events ON media_item_id = media_items.id";
    assert_eq!(server.schema.lines(entry).await, ["want_to_watch|f"]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"updated": 1, "unmatched": []}));
    assert_eq!(server.schema.lines(entry).await, ["completed|t"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn an_import_of_tv_times_that_fails_halfway_tells_and_keeps_what_it_did() {
    let fails = failing_once("episode_watches", ("INSERT", "new.season = 9"));
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, &fails).await;
    let file = tv_time(&[
        series(&["100,Dark,0", "101,Severance,0"]),
        episodes(&["100,1,1,2020-01-01 10:00:00", "101,9,1,2020-01-02 10:00:00"]),
    ]);
    let told = run(&server, PLAIN, &file).await;
    assert_eq!(told["stage"], json!("Failed"));
    let first = "Dark|watching|1|1|1|2020-01-01";
    let entries = [first, "Severance|watching|0"];
    assert_eq!(server.schema.lines(ENTRIES).await, entries);
    let summary = &told["summary"];
    let counts = (&summary["shows"], &summary["episodes"]);
    assert_eq!(counts, (&json!(2), &json!(1)));
    import(&server, PLAIN, &file).await;
    let all = [first, "Severance|watching|1|9|1|2020-01-02"];
    assert_eq!(server.schema.lines(ENTRIES).await, all);
    server.stop().await.remove().await;
}

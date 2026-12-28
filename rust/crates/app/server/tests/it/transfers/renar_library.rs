/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.399192
+ Revised: 	2026/12/28 08:29:11.635978
*/

//! What an import of Renar's own makes of the rows of a library.

use serde_json::{Value, json};

use super::{FULL, PLAIN, ask, import, renar, server};
use crate::running::Running;

/// A row with these fields besides what every one needs.
fn row(named: &Value, fields: &Value) -> Value {
    let mut row = named.as_object().expect("a title").clone();
    row.insert("status".to_owned(), json!("watching"));
    row.extend(fields.as_object().expect("fields").clone());
    Value::Object(row)
}

fn dark(fields: &Value) -> Value {
    row(
        &json!({"source": "series", "ref": "555", "title": "Dark", "year": 2017}),
        fields,
    )
}

fn heat(fields: &Value) -> Value {
    row(
        &json!({"source": "films", "ref": null, "title": "Heat"}),
        fields,
    )
}

async fn library(server: &Running, rows: &Value) -> Value {
    import(server, PLAIN, &renar(&json!({"library": rows}))).await
}

/// The rows of a query, after the server is stopped.
async fn left(server: Running, query: &str) -> Vec<String> {
    let schema = server.stop().await;
    let lines = schema.lines(query).await;
    schema.remove().await;
    lines
}

/// An entry with everything one can have, and what no entry can.
fn full_entry() -> Value {
    let episodes = json!([
        {"season": 1, "episode": 1, "rating": 70, "watched_at": "2020-01-03T20:00:00",
            "utc_offset_minutes": 60, "date_origin": "marked", "screen": "tv"},
        {"season": 1, "episode": 1, "watched_at": "2020-01-04T20:00:00"},
        {"season": 1, "episode": 2, "watched_at": "someday", "screen": "a wall",
            "date_origin": "guessed", "utc_offset_minutes": 9000},
        {"season": -1, "episode": 2}, {"season": 1}, 7]);
    let events = json!([
        {"season": 1, "episode": 1, "watched_at": "2020-01-03T20:00:00Z", "is_first_watch": true,
            "rating": 70},
        {"season": 1, "episode": 1, "watched_at": "2020-02-03T20:00:00Z"},
        {"season": 1, "watched_at": "2020-02-03T20:00:00Z"}, {"season": 1, "episode": 3}]);
    dark(&json!({
        "status": "paused", "rating": 88, "notes": " slow\u{0} burn ", "url": "https://a.example/",
        "is_favorite": true, "added_at": "2020-01-02T03:04:05+00:00",
        "episode_watches": episodes, "watch_events": events,
        "season_ratings": [{"season": 1, "rating": 80}, {"season": 1, "rating": 10},
            {"season": 2, "rating": 0}],
        "status_history": [{"status": "paused", "changed_at": "2020-03-01T00:00:00Z"},
            {"status": "nope"}, {"status": "watching", "changed_at": "whenever"}],
    }))
}

#[tokio::test]
async fn an_entry_comes_back_with_all_that_is_its_owners() {
    let server = server("").await;
    let file = json!([full_entry()]);
    let done = library(&server, &file).await;
    assert_eq!(done, json!({"library_entries": 1, "episodes": 2}));
    let again = library(&server, &file).await;
    let nothing = json!({"library_skipped": 1});
    assert_eq!(again, nothing, "the same file twice adds nothing");
    let schema = server.stop().await;
    // What is paused has the date of its last watch too, which the diary finds it by.
    let entry = "SELECT concat_ws('|', status, rating, notes, url, is_favorite, episodes_watched,
        current_season, current_episode, media_items.created_at AT TIME ZONE 'UTC',
        last_watched_at IS NULL, title, tmdb_id, year)
        FROM media_items JOIN titles ON titles.id = title_id";
    let kept = "paused|88|slow burn|https://a.example/|t|2|1|2|2020-01-02 03:04:05|f|Dark|555|2017";
    assert_eq!(schema.lines(entry).await, [kept]);
    let watches = "SELECT concat_ws('|', season, episode, coalesce(rating::text, '-'),
        coalesce(date_origin::text, '-'), coalesce(screen::text, '-'),
        coalesce(utc_offset_minutes::text, '-'), watched_at < '2021-01-01')
        FROM episode_watches ORDER BY episode";
    // A file can be edited: what it says was marked in the app is only imported.
    let numbers = ["1|1|70|imported|tv|60|t", "1|2|-|-|-|-|f"];
    assert_eq!(schema.lines(watches).await, numbers);
    let events = "SELECT concat_ws('|', season, episode, is_initial, watched_at AT TIME ZONE 'UTC')
        FROM watch_events ORDER BY watched_at";
    let happened = ["1|1|t|2020-01-03 20:00:00", "1|1|2020-02-03 20:00:00"];
    assert_eq!(schema.lines(events).await, happened);
    let seasons = "SELECT season || ' ' || rating FROM season_ratings";
    assert_eq!(schema.lines(seasons).await, ["1 80"]);
    let past = "SELECT status || ' ' || coalesce((changed_at AT TIME ZONE 'UTC')::text, '-')
        FROM status_changes ORDER BY id";
    let statuses = ["watching -", "paused 2020-03-01 00:00:00"];
    assert_eq!(schema.lines(past).await, statuses);
    schema.remove().await;
}

#[tokio::test]
async fn an_entry_that_is_there_is_filled_and_never_overwritten() {
    let server = server("").await;
    let own = r#"{"media_type": "film", "title": "Heat", "status": "watching", "notes": "mine"}"#;
    assert_eq!(ask(&server, PLAIN, ("POST /media", own)).await.0, 201);
    let file = json!([heat(
        &json!({"status": "completed", "rating": 90, "notes": "theirs",
        "url": "https://a.example/", "is_favorite": true, "added_at": "2020-01-02T03:04:05Z"})
    )]);
    assert_eq!(library(&server, &file).await, json!({"library_updated": 1}));
    let file = json!([heat(&json!({"rating": 10, "url": "https://b.example/"}))]);
    assert_eq!(library(&server, &file).await, json!({"library_skipped": 1}));
    let entry = "SELECT concat_ws('|', status, rating, notes, url, is_favorite,
        created_at > now() - interval '1 hour') FROM media_items";
    let kept = ["watching|90|mine|https://a.example/|t|t"];
    assert_eq!(left(server, entry).await, kept);
}

#[tokio::test]
async fn a_row_that_cant_be_used_is_counted_and_the_rest_go_in() {
    let server = server("").await;
    let long = "x".repeat(501);
    let file = json!([
        7, {}, {"source": "songs", "title": "Bad", "status": "watching"},
        dark(&json!({"status": "finished"})),
        row(&json!({"source": "series", "ref": null, "title": " "}), &json!({})),
        row(&json!({"source": "films", "ref": "0603", "title": ""}), &json!({})),
        heat(&json!({"rating": 101, "url": long, "is_favorite": "yes", "notes": 7,
            "added_at": "2999-01-01T00:00:00Z", "episode_watches": "none", "watch_events": {}})),
    ]);
    let done = library(&server, &file).await;
    assert_eq!(done, json!({"library_entries": 1, "library_skipped": 6}));
    let entry = "SELECT concat_ws('|', title, rating, media_items.url, is_favorite, notes,
        media_items.created_at <= now()) FROM media_items JOIN titles ON titles.id = title_id";
    assert_eq!(left(server, entry).await, ["Heat|f|t"]);
}

#[tokio::test]
async fn two_titles_of_one_name_stay_two_unless_one_has_no_number() {
    let server = server("").await;
    let of = |number: Value| {
        row(
            &json!({"source": "films", "ref": number, "title": "Heat"}),
            &json!({}),
        )
    };
    let file = json!([of(json!("11")), of(json!("12"))]);
    assert_eq!(library(&server, &file).await, json!({"library_entries": 2}));
    // A row without a number is one of those of its name; one with a number is not.
    let file = json!([of(Value::Null), of(json!("13")), of(json!("11"))]);
    let done = library(&server, &file).await;
    assert_eq!(done, json!({"library_entries": 1, "library_skipped": 2}));
    assert_eq!(
        left(server, "SELECT tmdb_id::text FROM titles ORDER BY 1").await,
        ["11", "12", "13"]
    );
}

/// A row of a series with these episodes watched.
fn seen(number: &str, status: &str, episodes: [(i32, i32); 2]) -> Value {
    let watches = episodes.map(|(season, episode)| {
        json!({"season": season, "episode": episode, "watched_at": "2020-01-01T00:00:00Z"})
    });
    row(
        &json!({"source": "series", "ref": number, "title": "x"}),
        &json!({"status": status, "episode_watches": watches}),
    )
}

#[tokio::test]
async fn a_series_with_every_episode_watched_is_caught_up() {
    let titles = "INSERT INTO titles (id, media_type, tmdb_id, title, total_episodes, show_status,
            created_at, updated_at)
        VALUES (1, 'tv_show', 1, 'Ended', 2, 'Ended', now(), now()),
            (2, 'tv_show', 2, 'Airing', 2, 'Returning Series', now(), now()),
            (3, 'tv_show', 3, 'Dropped', 2, 'Ended', now(), now()),
            (4, 'tv_show', 4, 'Special', 2, 'Ended', now(), now());
        SELECT setval('titles_id_seq', 10);";
    let server = server(titles).await;
    let file = json!([
        seen("1", "watching", [(1, 1), (1, 2)]),
        seen("2", "completed", [(1, 1), (1, 2)]),
        seen("3", "dropped", [(1, 1), (1, 2)]),
        seen("4", "watching", [(0, 1), (1, 1)]),
    ]);
    library(&server, &file).await;
    let statuses = "SELECT title || ' ' || status || ' ' || episodes_watched
        FROM media_items JOIN titles ON titles.id = title_id ORDER BY title_id";
    let settled = [
        "Ended completed 2",
        "Airing watching 2",
        "Dropped dropped 2",
        "Special watching 2",
    ];
    let schema = server.stop().await;
    assert_eq!(schema.lines(statuses).await, settled);
    // Nobody knows when an imported status came.
    let undated = "SELECT count(*) FILTER (WHERE changed_at IS NOT NULL)::text FROM status_changes";
    assert_eq!(schema.lines(undated).await, ["0"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_whole_title_has_one_first_watch_and_an_import_adds_no_more_than_its_limit() {
    let server = server("").await;
    let at = |day: usize, is_first: bool| json!({"watched_at": format!("2020-01-{day:02}T00:00:00Z"), "is_first_watch": is_first});
    let file = json!([heat(
        &json!({"watch_events": [at(1, true), at(2, true), at(2, false)]})
    )]);
    library(&server, &file).await;
    let file = json!([heat(
        &json!({"watch_events": [at(3, true), at(2, false), at(2, false)]})
    )]);
    assert_eq!(library(&server, &file).await, json!({"library_updated": 1}));
    let many: Vec<Value> = (0..50_001).map(|_| at(5, false)).collect();
    let one = json!([
        heat(&json!({"watch_events": many})),
        dark(&json!({"watch_events": many}))
    ]);
    library(&server, &one).await;
    let schema = server.stop().await;
    let first = "SELECT watched_at::date::text FROM watch_events WHERE is_initial";
    assert_eq!(schema.lines(first).await, ["2020-01-01"]);
    assert_eq!(
        schema
            .lines("SELECT count(*)::text FROM watch_events")
            .await,
        ["100004"]
    );
    schema.remove().await;
}

/// The owner changes an entry while its row is imported: neither change is lost.
#[tokio::test]
async fn an_edit_during_an_import_is_kept() {
    let server = server("").await;
    library(&server, &json!([dark(&json!({}))])).await;
    let episodes: Vec<Value> = (1..=300)
        .map(|n| json!({"season": 1, "episode": n}))
        .collect();
    let file =
        renar(&json!({"library": [dark(&json!({"rating": 90, "episode_watches": episodes}))]}));
    let (imported, edited) = tokio::join!(
        import(&server, PLAIN, &file),
        ask(
            &server,
            PLAIN,
            (
                "PATCH /media/1",
                r#"{"notes": "meanwhile", "is_favorite": true}"#
            )
        ),
    );
    assert_eq!((edited.0, &imported["episodes"]), (200, &json!(300)));
    let entry =
        "SELECT concat_ws('|', rating, notes, is_favorite, episodes_watched) FROM media_items";
    assert_eq!(left(server, entry).await, ["90|meanwhile|t|300"]);
}

#[tokio::test]
async fn an_import_touches_nothing_of_anyone_elses() {
    let server = server("").await;
    let own = r#"{"media_type": "film", "title": "Heat", "status": "watching", "notes": "mine"}"#;
    assert_eq!(ask(&server, FULL, ("POST /media", own)).await.0, 201);
    let list = ask(&server, FULL, ("POST /lists", r#"{"name": "Best"}"#)).await;
    assert_eq!(list.0, 201);
    let file = json!({
        "library": [heat(&json!({"notes": "theirs", "rating": 5}))],
        "lists": [{"name": "Best", "items": [{"source": "films", "ref": null, "title": "Heat"}]}],
        "comments": [{"id": 1, "source": "films", "title": "Heat", "text": "hello"}],
    });
    import(&server, PLAIN, &renar(&file)).await;
    let schema = server.stop().await;
    let entries = "SELECT concat_ws('|', user_id, notes, rating) FROM media_items ORDER BY user_id";
    assert_eq!(schema.lines(entries).await, ["1|theirs|5", "2|mine"]);
    let lists = "SELECT lists.user_id || ' ' || count(list_items.id) FROM lists
        LEFT JOIN list_items ON list_id = lists.id GROUP BY lists.id ORDER BY 1";
    assert_eq!(schema.lines(lists).await, ["1 1", "2 0"]);
    assert_eq!(
        schema.lines("SELECT user_id::text FROM comments").await,
        ["1"]
    );
    schema.remove().await;
}

/// Three series of one name: one without any number, and two that only another row can be about.
#[tokio::test]
async fn a_row_without_a_number_never_goes_into_the_entry_of_another_row() {
    let server = server("").await;
    let of = |fields: Value| {
        let mut row = json!({"source": "series", "ref": null, "title": "Dark"});
        let fields = fields.as_object().expect("fields").clone();
        row.as_object_mut().expect("a row").extend(fields);
        row
    };
    let numbered = row(
        &of(json!({"ref": "555"})),
        &json!({"notes": "the film catalogue's"}),
    );
    let other = row(
        &of(json!({"other_ref": "200"})),
        &json!({"notes": "TheTVDB's"}),
    );
    let bare = row(&of(json!({})), &json!({"notes": "nobody's"}));
    let notes = "SELECT concat_ws('|', tmdb_id, tvdb_id, notes)
        FROM media_items JOIN titles ON titles.id = title_id ORDER BY notes";
    library(&server, &json!([numbered])).await;
    // The first row has the name of the entry that the last one is about.
    let file = json!([bare, other, numbered]);
    let done = library(&server, &file).await;
    assert_eq!(done, json!({"library_entries": 2, "library_skipped": 1}));
    let again = library(&server, &file).await;
    assert_eq!(again, json!({"library_skipped": 3}), "each finds its own");
    let kept = ["200|TheTVDB's", "nobody's", "555|the film catalogue's"];
    let schema = server.stop().await;
    let mut lines = schema.lines(notes).await;
    lines.sort_unstable();
    let mut kept = kept.map(str::to_owned);
    kept.sort_unstable();
    assert_eq!(lines, kept);
    schema.remove().await;
}

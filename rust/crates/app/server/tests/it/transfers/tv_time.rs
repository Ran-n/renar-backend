/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.550612
+ Revised: 	2026/12/28 15:01:07.542362
*/

//! What an import of TV Time's makes of its series and films.

use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_tvdb::Tvdb;
use renar_platform_settings::Secret;
use serde_json::{Value, json};

use super::{PLAIN, ask, import, zipped};
use crate::around::catalogues;
use crate::running::Running;

const SPECIAL: &str = "Attack on Titan - Wall Sina, Goodbye";
const ENTRIES: &str =
    "SELECT concat_ws('|', media_type, tmdb_id, tvdb_id, title, year, status, rating,
        is_favorite, episodes_watched) FROM media_items JOIN titles ON titles.id = title_id
    ORDER BY media_items.id";

/// A table of an export, by the end of its name.
pub(super) fn table(name: &str, rows: &[&str]) -> (String, String) {
    (format!("gdpr-data/{name}.csv"), rows.join("\n"))
}

/// An export with these tables. Every one has the table of its series.
pub(super) fn tv_time(tables: &[(String, String)]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> = tables
        .iter()
        .map(|(name, rows)| (name.as_str(), rows.as_bytes()))
        .collect();
    if !tables
        .iter()
        .any(|(name, _)| name.ends_with("user_tv_show_data.csv"))
    {
        files.push(("gdpr-data/user_tv_show_data.csv", b"tv_show_id\n"));
    }
    zipped(&files)
}

/// The series with these rows: number, name, favourite.
pub(super) fn series(rows: &[&str]) -> (String, String) {
    let head = ["tv_show_id,tv_show_name,is_favorited"];
    table("user_tv_show_data", &[&head, rows].concat())
}

/// Episodes: the series, the season, the number and when.
pub(super) fn episodes(rows: &[&str]) -> (String, String) {
    table(
        "tracking-prod-records-v2",
        &[&["s_id,s_no,ep_no,created_at"], rows].concat(),
    )
}

/// Films: name, what was done, seconds, release, when, id.
pub(super) fn films(rows: &[&str]) -> (String, String) {
    let head = ["movie_name,type,runtime,release_date,created_at,uuid"];
    table("tracking-prod-records", &[&head, rows].concat())
}

fn found(asked: &Received) -> Value {
    let one = |id: i32, name: &str| json!([{"id": id, "name": name}]);
    let film = |id: i32, name: &str, year: i32| {
        json!([{"id": id, "title": name, "release_date": format!("{year}-05-06"),
            "poster_path": "/p.jpg"}])
    };
    let year = asked.asked("first_air_date_year");
    match (
        asked.path.as_str(),
        asked.asked("query"),
        asked.asked("primary_release_year"),
    ) {
        ("/search/tv", "Dark", _) => one(555, "Dark"),
        ("/search/tv", "Shogun", _) if year == "1980" => one(80, "Shōgun"),
        ("/search/tv", "Shogun", _) => one(24, "Shōgun"),
        ("/search/tv", "Attack on Titan", _) => one(777, "Attack on Titan"),
        ("/search/tv", "Die Hart 2", _) => one(90, "Die Hart 2"),
        ("/search/tv", "Its Other Name", _) => one(91, "A series by another name"),
        ("/search/movie", "Heat", "1995") => film(949, "Heat", 1995),
        ("/search/movie", "Heat", _) => film(950, "Heat", 1986),
        ("/search/movie", "Ran", "") => film(951, "Ran", 1985),
        ("/search/movie", "O Corpo", _) => film(952, "O Corpo Aberto", 2020),
        ("/search/movie", "ドラゴンボール超スーパーヒーロー", _) => {
            film(953, "Dragon Ball", 2022)
        }
        _ => json!([]),
    }
}

/// The film catalogue of these tests.
pub(super) fn answer(asked: &Received) -> Canned {
    let body = match asked.path.as_str() {
        "/find/100" => json!({"tv_results": [{"id": "x"}, {"id": 555, "name": "Dark"}]}),
        "/find/101" => json!({"tv_results": [{"id": 556, "name": "Severance"}]}),
        "/tv/555" => json!({"number_of_episodes": 2, "episode_run_time": [50, 61],
            "genres": [{"name": "Mystery"}], "poster_path": "/dark.jpg"}),
        "/tv/556" => json!({"number_of_episodes": 9}),
        "/tv/777" => json!({"number_of_episodes": 90, "seasons": [{"season_number": 0},
            {"season_number": "one"}, {"season_number": 1}]}),
        "/tv/777/season/0" => json!({"episodes": [{"episode_number": 3, "name": "Goodbye"},
            {"episode_number": 17, "name": "Lost Girls: Wall Sina, Goodbye (1)"}]}),
        path if path.starts_with("/search/") => json!({"results": found(asked)}),
        path if path.starts_with("/find/") => json!({"tv_results": []}),
        _ => return Canned::json(404, &json!({})),
    };
    Canned::json(200, &body)
}

/// A server that has that catalogue.
pub(super) async fn beside(catalogue: &FakeService, first: &str) -> Running {
    let outside = catalogues((catalogue.address(), "http://127.0.0.1:9"));
    Running::beside(outside, first).await
}

/// A title someone has, as the app or an earlier import left it.
fn has(kind: &str, (of_films, of_series): (&str, &str), title: &str) -> String {
    let key = if (of_films, of_series) == ("NULL", "NULL") {
        format!("'{}'", title.to_lowercase())
    } else {
        "NULL".to_owned()
    };
    format!(
        "INSERT INTO titles (id, media_type, tmdb_id, tvdb_id, title, title_key, created_at, updated_at)
        VALUES (1, '{kind}', {of_films}, {of_series}, '{title}', {key}, now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (1, 1, 'watching', 0, false, now(), now());"
    )
}

/// Series with everything the file says of one, and rows of no use.
fn some_series() -> Vec<u8> {
    tv_time(&[
        series(&[
            "100,Dark,1",
            "101,Severance,0",
            "102,Shogun 1980,0",
            "103,Nowhere,0",
            "104, ,0",
            "../7,Odd,0",
            "105",
        ]),
        table(
            "followed_tv_show",
            &["tv_show_id,archived", "101,1", "100,0"],
        ),
        table(
            "user_show_special_status",
            &["tv_show_id,status", "102,for_later", "103,other"],
        ),
        table(
            "tv_show_rate",
            &["tv_show_id,rating", "100,4", "101,7", "103,0"],
        ),
        episodes(&[
            "100,1,1,2020-01-01 10:00:00",
            "100,1,1,2021-01-01 10:00:00",
            "100,1,2,not a date",
            "999,1,1,",
            "100,one,1,",
            "100,1,-1,",
            "101,1,1,",
        ]),
    ])
}

#[tokio::test]
async fn series_come_in_with_how_someone_stood_with_them() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let file = some_series();
    let done = import(&server, PLAIN, &file).await;
    let all = json!({"shows": 4, "episodes": 3, "skipped": 3, "unmatched": ["Nowhere"]});
    assert_eq!(done, all);
    let asked = catalogue.received();
    assert!(
        asked.iter().all(|one| !one.path.contains("..")),
        "an id no one has is not asked for"
    );
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"skipped": 7, "unmatched": ["Nowhere"]}));
    let schema = server.stop().await;
    let entries = [
        "tv_show|555|100|Dark|completed|80|t|2",
        "tv_show|556|101|Severance|dropped|70|f|1",
        "tv_show|80|Shōgun|want_to_watch|f|0",
        "tv_show|103|Nowhere|watching|f|0",
    ];
    assert_eq!(schema.lines(ENTRIES).await, entries);
    let dates = "SELECT episode || ' ' || date_origin || ' ' || (watched_at < '2020-02-01')
        FROM episode_watches WHERE media_item_id = 1 ORDER BY episode";
    assert_eq!(
        schema.lines(dates).await,
        ["1 imported true", "2 assumed false"]
    );
    let details =
        "SELECT concat_ws('|', runtime_minutes, total_episodes, poster_url, name) FROM titles
        JOIN title_genres ON title_id = titles.id JOIN genres ON genres.id = genre_id";
    let poster = "https://image.tmdb.org/t/p/w500/dark.jpg";
    assert_eq!(
        schema.lines(details).await,
        [format!("56|2|{poster}|Mystery")]
    );
    schema.remove().await;
}

/// Films known by a name, a year, or neither, and what is done with them.
fn some_films() -> Vec<u8> {
    tv_time(&[films(&[
        "Heat,follow,10200,1995-12-15,2019-01-01 00:00:00,a",
        "Heat,watch,,,2020-01-01 10:00:00,a",
        "Heat,rewatch,,,2021-01-01 10:00:00,a",
        "Ran,towatch,0,1984-01-01,,b",
        "O Corpo Oberto,watch,,,,c",
        "ドラゴンボール超スーパー ヒーロー,towatch,,,,d",
        "Die Hart 2,watch,,,2020-03-01 00:00:00,e",
        "Unheard of,towatch,999999999999999999999,20x5,,f",
        " ,watch,,,,g",
    ])])
}

#[tokio::test]
async fn films_are_found_by_name_and_year_and_dated_by_their_first_watch() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let file = some_films();
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"movies": 6, "unmatched": ["Unheard of"]}));
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(
        again,
        json!({"skipped": 6, "unmatched": []}),
        "a film known by name isn't searched"
    );
    let schema = server.stop().await;
    let entries = [
        "film|949|Heat|1995|completed|f|0",
        "film|951|Ran|1985|want_to_watch|f|0",
        "film|952|O Corpo Aberto|2020|completed|f|0",
        "film|953|Dragon Ball|2022|want_to_watch|f|0",
        "tv_show|90|Die Hart 2|completed|f|0",
        "film|Unheard of|want_to_watch|f|0",
    ];
    assert_eq!(schema.lines(ENTRIES).await, entries);
    let watches = "SELECT concat_ws(' ', media_item_id, is_initial, date_origin,
        (watched_at AT TIME ZONE 'UTC')::date < '2025-01-01', last_watched_at = watched_at)
        FROM watch_events JOIN media_items ON media_items.id = media_item_id ORDER BY 1";
    let dated = ["1 t imported t t", "3 t assumed f t", "5 t imported t t"];
    assert_eq!(schema.lines(watches).await, dated);
    let undated = "SELECT count(*)::text FROM status_changes WHERE changed_at IS NOT NULL";
    assert_eq!(schema.lines(undated).await, ["0"]);
    assert_eq!(
        schema
            .lines("SELECT runtime_minutes::text FROM titles WHERE tmdb_id = 949")
            .await,
        ["170"]
    );
    schema.remove().await;
}

/// The rows of one id are one film, whatever their dates say, and a date of the year 1 is none at all.
#[tokio::test]
async fn rows_of_one_id_are_one_film_whatever_years_they_have() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let file = tv_time(&[films(&[
        "Heat,towatch,,1995-12-15,,a",
        "Heat,towatch,,1986-08-01,,b",
        "Heat,watch,,0001-01-01,2020-01-01 10:00:00,a",
        "Heat,rewatch,,1996-02-01,2021-01-01 10:00:00,a",
        "Ran,watch,,0001-01-01,0001-01-01 00:00:00,c",
    ])]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"movies": 3, "unmatched": []}));
    let schema = server.stop().await;
    let entries = [
        "film|949|Heat|1995|completed|f|0",
        "film|950|Heat|1986|want_to_watch|f|0",
        "film|951|Ran|1985|completed|f|0",
    ];
    assert_eq!(schema.lines(ENTRIES).await, entries);
    let watches =
        "SELECT concat_ws(' ', media_item_id, date_origin, extract(year FROM watched_at) > 2000)
        FROM watch_events ORDER BY 1";
    let dated = ["1 imported t", "3 assumed t"];
    assert_eq!(schema.lines(watches).await, dated);
    schema.remove().await;
}

#[tokio::test]
async fn what_someone_has_is_filled_and_never_overwritten() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, &has("tv_show", ("555", "NULL"), "Dark")).await;
    let own = r#"{"status": "paused", "is_favorite": true}"#;
    assert_eq!(ask(&server, PLAIN, ("PATCH /media/1", own)).await.0, 200);
    let mark = ("PUT /media/1/episodes/1/1", r#"{"watched": true}"#);
    assert_eq!(ask(&server, PLAIN, mark).await.0, 200);
    let of = |rate: &str| {
        tv_time(&[
            series(&["100,Dark,0"]),
            table("tv_show_rate", &["tv_show_id,rating", rate]),
            episodes(&["100,1,1,2020-01-01 10:00:00", "100,2,1,2020-01-02 10:00:00"]),
        ])
    };
    let done = import(&server, PLAIN, &of("100,5")).await;
    assert_eq!(done, json!({"updated": 1, "episodes": 1, "unmatched": []}));
    let done = import(&server, PLAIN, &of("100,1")).await;
    assert_eq!(done, json!({"skipped": 1, "unmatched": []}));
    let schema = server.stop().await;
    let entries = ["tv_show|555|Dark|paused|100|t|2"];
    assert_eq!(
        schema.lines(ENTRIES).await,
        entries,
        "every episode is watched, and it is paused"
    );
    let first = "SELECT (watched_at > now() - interval '1 hour')::text FROM episode_watches
        WHERE season = 1";
    assert_eq!(schema.lines(first).await, ["true"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_name_only_leads_to_what_has_no_number_unless_no_catalogue_knows_it() {
    let watched = tv_time(&[films(&["Heat,watch,,1995-01-01,,a"])]);
    let unknown = tv_time(&[films(&["Lost,watch,,,,a"])]);
    for (first, file, done, entries) in [
        // A remake is another film.
        (
            has("film", ("2", "NULL"), "Heat"),
            &watched,
            json!({"movies": 1, "unmatched": []}),
            2,
        ),
        // One an earlier import couldn't find is found now.
        (
            has("film", ("NULL", "NULL"), "Heat"),
            &watched,
            json!({"updated": 1, "unmatched": []}),
            1,
        ),
        // What no catalogue knows is whatever goes by its name.
        (
            has("film", ("2", "NULL"), "Lost"),
            &unknown,
            json!({"updated": 1, "unmatched": ["Lost"]}),
            1,
        ),
    ] {
        let catalogue = FakeService::start(answer).await.expect("a service");
        let server = beside(&catalogue, &first).await;
        assert_eq!(import(&server, PLAIN, file).await, done);
        let schema = server.stop().await;
        assert_eq!(schema.lines(ENTRIES).await.len(), entries, "{done}");
        schema.remove().await;
    }
}

#[tokio::test]
async fn two_rows_of_one_title_make_one_entry_with_the_episodes_of_both() {
    let catalogue = FakeService::start(|asked| match asked.path.as_str() {
        path if path.starts_with("/find/") => {
            Canned::json(200, &json!({"tv_results": [{"id": 555, "name": "Dark"}]}))
        }
        _ => answer(asked),
    });
    let catalogue = catalogue.await.expect("a service");
    let server = beside(&catalogue, "").await;
    let rows: Vec<String> = (1..=12).map(|id| format!("{id},Dark {id},0")).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let seen: Vec<String> = (1..=12).map(|id| format!("{id},1,{id},")).collect();
    let seen: Vec<&str> = seen.iter().map(String::as_str).collect();
    let done = import(&server, PLAIN, &tv_time(&[series(&rows), episodes(&seen)])).await;
    assert_eq!(done, json!({"shows": 1, "episodes": 12, "unmatched": []}));
    let schema = server.stop().await;
    assert_eq!(
        schema.lines(ENTRIES).await,
        ["tv_show|555|1|Dark|completed|f|12"]
    );
    schema.remove().await;
}

#[tokio::test]
async fn a_special_that_was_watched_is_an_episode_of_its_series() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let film = |done: &str| {
        tv_time(&[films(&[&format!(
            "\"{SPECIAL}\",{done},,,2020-01-01 10:00:00,a"
        )])])
    };
    let waits = import(&server, PLAIN, &film("towatch")).await;
    assert_eq!(waits, json!({"movies": 1, "unmatched": [SPECIAL]}));
    let done = import(&server, PLAIN, &film("watch")).await;
    assert_eq!(done, json!({"updated": 1, "episodes": 1, "unmatched": []}));
    let again = import(&server, PLAIN, &film("watch")).await;
    assert_eq!(again, json!({"skipped": 1, "unmatched": []}));
    // A series by that name is only one when episodes of it were watched.
    let row = format!("900,\"{SPECIAL}\",0");
    let done = import(&server, PLAIN, &tv_time(&[series(&[&row])])).await;
    assert_eq!(done["unmatched"], json!([SPECIAL]));
    let done = import(
        &server,
        PLAIN,
        &tv_time(&[series(&[&row]), episodes(&["900,1,1,"])]),
    )
    .await;
    assert_eq!(done["unmatched"], json!([]));
    let schema = server.stop().await;
    let special = "SELECT concat_ws(' ', title, season, episode, status, date_origin)
        FROM episode_watches JOIN media_items ON media_items.id = media_item_id
        JOIN titles ON titles.id = title_id WHERE season = 0";
    let kept = ["Attack on Titan 0 17 watching imported"];
    assert_eq!(schema.lines(special).await, kept);
    schema.remove().await;
}

pub(super) fn tvdb_answer(asked: &Received) -> Canned {
    let body = match asked.path.as_str() {
        "/login" => json!({"data": {"token": "made-up"}}),
        "/series/200/extended" => json!({"data": {"name": "Only there", "year": "1999",
            "averageRuntime": 25, "status": {"name": "Ended"}}}),
        "/series/200/episodes/default" => json!({"data": {"episodes": [
            {"seasonNumber": 1, "number": 1, "name": "One", "aired": "1999-01-01"},
            {"seasonNumber": 1, "number": 2, "name": "Two"}, {"number": 3}]}}),
        "/series/201/extended" => {
            json!({"data": {"name": "Its Name", "aliases": [{"name": "Its Other Name"}]}})
        }
        _ => return Canned::json(404, &json!({})),
    };
    Canned::json(200, &body)
}

/// A server that has both catalogues.
pub(super) async fn beside_both(
    (films, series): (&FakeService, &FakeService),
    first: &str,
) -> Running {
    let mut outside = catalogues((films.address(), "http://127.0.0.1:9"));
    let key = Secret::new("made-up".to_owned());
    outside.catalogues.tvdb = Tvdb::at((series.address(), series.address()), key);
    Running::beside(outside, first).await
}

#[tokio::test]
async fn the_tvdb_helps_with_names_and_with_what_no_one_else_has() {
    let tvdb = FakeService::start(tvdb_answer).await.expect("a service");
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside_both((&catalogue, &tvdb), "").await;
    let head = "id,parent_comment_id,tv_show_id,comment,created_at";
    let file = tv_time(&[
        series(&["200,Somewhere,0", "201,Elsewhere,0"]),
        episodes(&["200,1,1,", "200,1,2,"]),
        table("show_comment", &[head, "1,,200,hello,"]),
    ]);
    let done = import(&server, PLAIN, &file).await;
    let all = json!({"shows": 2, "episodes": 2, "comments": 1, "unmatched": []});
    assert_eq!(done, all);
    let schema = server.stop().await;
    let kept = [
        "tv_show|200|Only there|1999|completed|f|2",
        "tv_show|91|201|A series by another name|watching|f|0",
    ];
    assert_eq!(schema.lines(ENTRIES).await, kept);
    let names = "SELECT string_agg(name, ' ' ORDER BY episode_number) FROM episodes";
    assert_eq!(schema.lines(names).await, ["One Two"]);
    schema.remove().await;
}

/// What only `TheTVDB` knew is kept under its number there, until the film catalogue has it.
#[tokio::test]
async fn a_series_the_film_catalogue_knows_by_now_takes_its_number() {
    let tvdb = FakeService::start(tvdb_answer).await.expect("a service");
    let catalogue = FakeService::start(|asked| {
        if asked.path != "/find/200" {
            return answer(asked);
        }
        let known = json!({"tv_results": [{"id": 2000, "name": "Known now"}]});
        Canned::json(200, &known)
    });
    let catalogue = catalogue.await.expect("a service");
    let first = has("tv_show", ("NULL", "200"), "Only there");
    let server = beside_both((&catalogue, &tvdb), &first).await;
    let done = import(&server, PLAIN, &tv_time(&[series(&["200,Somewhere,0"])])).await;
    assert_eq!(done, json!({"skipped": 1, "unmatched": []}));
    let schema = server.stop().await;
    let kept = ["tv_show|2000|200|Known now|watching|f|0"];
    assert_eq!(schema.lines(ENTRIES).await, kept);
    schema.remove().await;
}

/// Without any catalogue every title is kept by its name, and is found there again.
#[tokio::test]
async fn with_every_catalogue_silent_nothing_is_lost() {
    let server = super::server("").await;
    let file = tv_time(&[
        series(&["100,Dark,1"]),
        episodes(&["100,1,1,2020-01-01 10:00:00"]),
        films(&["Heat,watch,,,2020-01-01 10:00:00,a"]),
    ]);
    let done = import(&server, PLAIN, &file).await;
    let all = json!({"shows": 1, "episodes": 1, "movies": 1, "unmatched": ["Dark", "Heat"]});
    assert_eq!(done, all);
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"skipped": 2, "unmatched": ["Dark", "Heat"]}));
    server.stop().await.remove().await;
}

/// The grade a planned film has is no watch: the export says when that was.
#[tokio::test]
async fn a_planned_film_with_a_grade_gets_the_day_the_export_says() {
    let server = super::server("").await;
    let planned = r#"{"media_type": "film", "title": "Heat", "status": "want_to_watch"}"#;
    assert_eq!(ask(&server, PLAIN, ("POST /media", planned)).await.0, 201);
    let grade = r#"{"rating": 80}"#;
    let entry = "SELECT id::text FROM media_items ORDER BY id DESC LIMIT 1";
    let entry = server.schema.lines(entry).await.remove(0);
    let call = format!("PATCH /media/{entry}");
    assert_eq!(ask(&server, PLAIN, (&call, grade)).await.0, 200);
    let file = tv_time(&[films(&["Heat,watch,,,2020-01-01 10:00:00,a"])]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"updated": 1, "unmatched": ["Heat"]}));
    let events = format!(
        "SELECT concat_ws(' ', (watched_at AT TIME ZONE 'UTC')::date, date_origin, rating)
        FROM watch_events WHERE media_item_id = {entry}"
    );
    let dated = ["2020-01-01 imported 80"];
    assert_eq!(server.schema.lines(&events).await, dated);
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"skipped": 1, "unmatched": ["Heat"]}));
    assert_eq!(server.schema.lines(&events).await, dated);
    server.stop().await.remove().await;
}

/// Two films called Heat, one of whose rows doesn't say which it is but by its id, and one called Ran, whose
/// watch has neither.
fn namesakes() -> Vec<u8> {
    let on_both = "[map[type:movie uuid:b] map[type:movie uuid:a]]";
    tv_time(&[
        films(&[
            "Heat,watch,,,2020-01-01 10:00:00,a",
            "Heat,towatch,,1986-08-01,,b",
            "Heat,follow,10200,1995-12-15,,a",
            "Ran,watch,,,2021-01-01 10:00:00,",
            "Ran,follow,,1985-06-01,,c",
        ]),
        table(
            "lists-prod-lists",
            &["objects,type,name", &format!("{on_both},list,Both")],
        ),
        table(
            "comments-prod-comments",
            &["uuid,type,movie_name,text", "x,comment,Heat,seen"],
        ),
    ])
}

#[tokio::test]
async fn two_films_of_one_name_stay_two() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let file = namesakes();
    let done = import(&server, PLAIN, &file).await;
    let all = json!({"movies": 3, "lists": 1, "list_items": 2, "comments": 1, "unmatched": []});
    assert_eq!(done, all);
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(
        (&again["skipped"], &again["movies"]),
        (&json!(3), &json!(null))
    );
    let schema = server.stop().await;
    let entries = [
        "film|949|Heat|1995|completed|f|0",
        "film|950|Heat|1986|want_to_watch|f|0",
        "film|951|Ran|1985|completed|f|0",
    ];
    assert_eq!(schema.lines(ENTRIES).await, entries);
    let listed = "SELECT tmdb_id::text FROM list_items JOIN titles ON titles.id = title_id
        ORDER BY position";
    assert_eq!(schema.lines(listed).await, ["950", "949"]);
    // A comment has only the name: it goes to the one that was watched.
    let about = "SELECT tmdb_id::text FROM comments JOIN titles ON titles.id = title_id";
    assert_eq!(schema.lines(about).await, ["949"]);
    schema.remove().await;
}

/// The entry that no catalogue knew at the first import is that of the film of its year. It wasn't watched since, so
/// nothing is looked up for it and it stays without a number.
#[tokio::test]
async fn an_unmatched_film_is_found_again_by_its_year_beside_its_namesake() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let first = has("film", ("NULL", "NULL"), "Heat");
    let first = format!("{first} UPDATE titles SET year = 1986;");
    let server = beside(&catalogue, &first).await;
    let done = import(&server, PLAIN, &namesakes()).await;
    assert_eq!(
        (&done["movies"], &done["errors"]),
        (&json!(2), &json!(null)),
        "{done}"
    );
    let schema = server.stop().await;
    let entries = [
        "film|Heat|1986|watching|f|0",
        "film|949|Heat|1995|completed|f|0",
        "film|951|Ran|1985|completed|f|0",
    ];
    assert_eq!(schema.lines(ENTRIES).await, entries);
    schema.remove().await;
}

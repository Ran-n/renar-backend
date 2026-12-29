/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:32:24.278496
+ Revised: 	2026/12/29 19:45:27.108213
*/

//! The badges for watching what got out before its air date, from the tap to a leak that was none.

use std::time::Duration;

use serde_json::{Value, json};

use super::{asked, read, server, token};
use crate::running::Running;

/// Account 1 shows leaks and is up to date with a series, whose next two episodes leaked: one an hour ago
/// and one two days ago.
const ROWS: &str = "UPDATE users SET shows_leaks = true WHERE id = 1;
    INSERT INTO user_streaks (user_id, last_day, run_days, longest) VALUES (1, '2020-06-01', 1, 1);
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (20, 'tv_show', 'Larkhollow', now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT 20, 1, n, (now() AT TIME ZONE 'UTC')::date + 4 + n, now() FROM generate_series(1, 9) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, is_favorite, episodes_watched, created_at,
        updated_at) VALUES (20, 1, 20, 'watching', false, 0, now(), now());
    INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at, opened_at)
        VALUES (20, 1, 1, now(), now() - interval '1 hour'), (20, 1, 2, now(), now() - interval '2 days');";
const HELD: &str = "SELECT concat_ws('|', badge_code, coalesce(title_id::text, '-'), tier)
    FROM user_badges WHERE badge_code NOT IN ('binge', 'daily_streak', 'year') ORDER BY badge_code, tier";
const TOLD: &str = "SELECT concat_ws('|', title, body) FROM notifications
    WHERE title NOT LIKE '%streak' AND title NOT LIKE '%Binge' ORDER BY title";

async fn mark(server: &Running, episode: i32) {
    let call = format!("PUT /media/20/episodes/1/{episode}");
    let answer = server.ask(&call, &token(1), "{}").await;
    assert_eq!(answer.status, 200, "{}", read(&answer));
    server.settled().await;
}

/// Waits until the server has worked the badges out again by itself.
async fn until_held(server: &Running, expected: &[&str]) {
    let same = async {
        while server.schema.lines(HELD).await != expected {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let same = tokio::time::timeout(Duration::from_secs(90), same).await;
    let held = server.schema.lines(HELD).await;
    assert!(same.is_ok(), "{held:?}");
}

#[tokio::test]
async fn an_early_tap_earns_them_and_a_false_leak_takes_them_back() {
    let server = server(ROWS).await;
    mark(&server, 2).await;
    let one = ["time_traveller|-|1"];
    assert_eq!(server.schema.lines(HELD).await, one, "two days after");
    mark(&server, 1).await;
    // Right after it got out, which is as good as on air: a premiere too.
    let all = [
        "fresh_from_the_future|-|1",
        "on_air|20|1",
        "time_traveller|-|1",
        "time_traveller|-|2",
    ];
    assert_eq!(server.schema.lines(HELD).await, all);
    let told = server.schema.lines(TOLD).await;
    let expected = [
        "Badge earned: Fresh from the Future|Unranked",
        "Badge earned: On air|Larkhollow · Unranked",
        "Badge earned: Time Traveller|Unranked",
        "Badge earned: Time Traveller|Wood",
    ];
    let mut told: Vec<&str> = told.iter().map(String::as_str).collect();
    told.sort_unstable();
    assert_eq!(told, expected);
    // The setting is off later on: nothing goes.
    let off = "UPDATE users SET shows_leaks = false";
    server.schema.run(off).await;
    let mine = asked(&server, ("GET /badges/mine", 1)).await;
    assert!(mine.to_string().contains("time_traveller"));
    // It never got out: the watch stays, and what it gave goes.
    let close = "UPDATE episode_leaks SET refused_at = now() WHERE episode_number = 1";
    server.schema.run(close).await;
    until_held(&server, &one).await;
    let watched = "SELECT count(*)::text FROM episode_watches";
    assert_eq!(server.schema.lines(watched).await, ["2"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_place_of_a_level_that_goes_is_for_the_one_below() {
    let shown = "INSERT INTO user_badges (user_id, badge_code, tier, earned_at, seen_at, showcase_position)
        VALUES (1, 'time_traveller', 1, now(), now(), NULL),
            (1, 'time_traveller', 2, now(), now(), 1);
        INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        VALUES (20, 1, 1, now()), (20, 1, 2, now());
        INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
        VALUES (20, 1, 1, now(), 'marked'), (20, 1, 2, now(), 'marked');
        UPDATE episode_leaks SET refused_at = now() + interval '1 second' WHERE episode_number = 1;";
    let server = server(&format!("{ROWS}{shown}")).await;
    until_held(&server, &["time_traveller|-|1"]).await;
    let place =
        "SELECT showcase_position::text FROM user_badges WHERE badge_code = 'time_traveller'";
    assert_eq!(server.schema.lines(place).await, ["1"]);
    server.stop().await.remove().await;
}

/// The badges about a title that somebody else sees, as code and tier, and all the codes they see.
async fn seen_by_another(server: &Running) -> (Vec<String>, String) {
    let shelf = asked(server, ("GET /users/1/badges", 2)).await;
    let badges = shelf["badges"].as_array().expect("a list").iter();
    let about = badges.filter(|badge| !badge["title"].is_null());
    let about = about.map(|badge| {
        format!(
            "{} {}",
            badge["code"].as_str().expect("a code"),
            badge["tier"]
        )
    });
    let mut about: Vec<String> = about.collect();
    about.sort_unstable();
    (about, shelf.to_string())
}

/// A badge that names the show would give an early watch away.
#[tokio::test]
async fn others_see_a_level_of_a_show_once_what_gave_it_airs() {
    let both = "UPDATE episode_leaks SET opened_at = now() - interval '1 hour';";
    let server = server(&format!("{ROWS}{both}")).await;
    mark(&server, 1).await;
    mark(&server, 2).await;
    let mine = asked(&server, ("GET /badges/mine", 1)).await.to_string();
    assert!(mine.contains("Larkhollow") && mine.contains("on_air") && mine.contains("binge"));
    let (about, all) = seen_by_another(&server).await;
    assert!(about.is_empty(), "{about:?}");
    assert!(all.contains("time_traveller") && all.contains("fresh_from_the_future"));
    // A watch that is taken back leaves its levels, and they say no less then.
    let (call, gone) = ("PUT /media/20/episodes/1/2", r#"{"watched": false}"#);
    let answer = server.ask(call, &token(1), gone).await;
    assert_eq!(answer.status, 200);
    server.settled().await;
    assert!(seen_by_another(&server).await.0.is_empty());
    let airs =
        "UPDATE episodes SET air_date = (now() AT TIME ZONE 'UTC')::date WHERE episode_number < 3";
    server.schema.run(airs).await;
    assert_eq!(
        seen_by_another(&server).await.0,
        ["binge 1", "on_air 1", "on_air 2"]
    );
    server.stop().await.remove().await;
}

/// What was earned without the early watches stays, with the day it was earned then.
#[tokio::test]
async fn others_see_what_the_other_watches_are_enough_for() {
    let aired = "UPDATE episode_leaks SET first_seen_at = now() - interval '1 hour';
        UPDATE episodes SET air_date = (now() AT TIME ZONE 'UTC')::date WHERE episode_number > 7;
        INSERT INTO user_badges (user_id, badge_code, title_id, tier, earned_at, seen_at)
        VALUES (1, 'on_air', 20, 3, '2020-05-01', now());";
    let server = server(&format!("{ROWS}{aired}")).await;
    for episode in [1, 8, 9] {
        mark(&server, episode).await;
    }
    // The early one was ten minutes before the others.
    let before =
        "UPDATE watch_events SET watched_at = watched_at - interval '10 minutes' WHERE episode = 1;
        UPDATE user_badges SET earned_at = (SELECT min(watched_at) FROM watch_events)
        WHERE badge_code = 'on_air' AND tier = 1";
    server.schema.run(before).await;
    let times = "SELECT to_char(watched_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS') FROM watch_events
        WHERE episode IN (1, 8) ORDER BY episode";
    let [early, later] = &server.schema.lines(times).await[..] else {
        panic!("two watches")
    };
    let earned = async |call, user| {
        let shelf = asked(&server, (call, user)).await;
        let badges = shelf["badges"].as_array().expect("a list").clone();
        let of = |tier: i32| {
            let found = badges
                .iter()
                .find(|one| one["code"] == "on_air" && one["tier"] == tier);
            found.map(|one| one["earned_at"].as_str().expect("a moment")[..19].to_owned())
        };
        [of(1), of(3)]
    };
    let old = Some("2020-05-01T00:00:00".to_owned());
    let mine = earned("GET /badges/mine", 1).await;
    assert_eq!(mine, [Some(early.clone()), old.clone()]);
    let theirs = earned("GET /users/1/badges", 2).await;
    assert_eq!(theirs, [Some(later.clone()), old]);
    server.stop().await.remove().await;
}

/// The picture of a whole year has the titles watched most in it, so also a series begun early.
#[tokio::test]
async fn others_see_a_series_begun_early_in_no_picture() {
    let server = server(ROWS).await;
    mark(&server, 1).await;
    let year = "UPDATE titles SET poster_url = 'p.jpg' WHERE id = 20;
        INSERT INTO user_badges (user_id, badge_code, tier, earned_at)
        VALUES (1, 'year', extract(year FROM now()), now())";
    server.schema.run(year).await;
    let pictured = async |call, user| {
        let shelf = asked(&server, (call, user)).await;
        let badges = shelf["badges"].as_array().expect("a list").iter();
        let years = badges.filter(|badge| badge["code"] == "year");
        let years: Vec<Value> = years.map(|badge| badge["most_watched"].clone()).collect();
        years
    };
    assert_eq!(pictured("GET /badges/mine", 1).await, [json!([20])]);
    let theirs = "GET /users/1/badges";
    assert_eq!(pictured(theirs, 2).await, [Value::Null]);
    let airs =
        "UPDATE episodes SET air_date = (now() AT TIME ZONE 'UTC')::date WHERE episode_number = 1";
    server.schema.run(airs).await;
    assert_eq!(pictured(theirs, 2).await, [json!([20])]);
    server.stop().await.remove().await;
}

/// A badge names the show also when nothing is known of a leak any more.
#[tokio::test]
async fn a_level_is_hidden_also_without_a_leak() {
    let both = "UPDATE episode_leaks SET opened_at = now() - interval '1 hour';";
    let server = server(&format!("{ROWS}{both}")).await;
    mark(&server, 1).await;
    mark(&server, 2).await;
    for lost in [
        "DELETE FROM episodes WHERE episode_number < 3",
        "INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
            SELECT 20, 1, n, (now() AT TIME ZONE 'UTC')::date + 4 + n, now() FROM generate_series(1, 2) AS n;
        DELETE FROM episode_leaks",
    ] {
        server.schema.run(lost).await;
        assert!(seen_by_another(&server).await.0.is_empty(), "{lost}");
    }
    server.stop().await.remove().await;
}

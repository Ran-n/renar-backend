/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:32:24.164812
+ Revised: 	2026/12/29 23:41:39.920259
*/

//! Episodes that got out before their air date: what is told of them, and to whom.

use chrono::{Days, Utc};
use serde_json::{Value, json};

use super::{read, token};
use crate::around::{catalogues, nobody};
use crate::running::Running;
use crate::upkeep::bench::Catalogue;

mod others;
mod stored;

/// Accounts of the seed: the second one shows leaks, and the others don't.
const PLAIN: i32 = 1;
const SHOWS: i32 = 2;
/// Three accounts are up to date with a series whose third episode, of five days from now, leaked an hour ago.
/// They changed something of their entries a day after they last watched.
/// Another leak only waits, for the fourth. The first account follows the two others.
const SERIES: &str = "UPDATE users SET shows_leaks = true WHERE id = 2;
    INSERT INTO titles (id, media_type, tmdb_id, title, total_episodes, total_seasons, show_status, created_at,
        updated_at) VALUES (1, 'tv_show', 5, 'Larkhollow', 4, 1, 'Returning Series', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO episodes (title_id, season, episode_number, name, air_date, updated_at)
    VALUES (1, 1, 1, 'Salt', '2020-01-01', now()), (1, 1, 2, 'Tides', '2020-01-08', now()),
        (1, 1, 3, 'Reeds', (now() AT TIME ZONE 'UTC')::date + 5, now()),
        (1, 1, 4, 'Sand', (now() AT TIME ZONE 'UTC')::date + 12, now());
    INSERT INTO media_items (id, user_id, title_id, status, current_season, current_episode,
        episodes_watched, is_favorite, created_at, updated_at)
    SELECT n, n, 1, 'watching', 1, 2, 2, false, now() - interval '9 days', now() - interval '1 day'
    FROM generate_series(1, 3) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    SELECT n, 1, e, now() - interval '2 days' FROM generate_series(1, 3) AS n, generate_series(1, 2) AS e;
    INSERT INTO follows (follower_id, followed_id, created_at) VALUES (1, 2, now()), (1, 3, now());
    INSERT INTO episode_leaks (title_id, season, episode_number, first_seen_at, opened_at)
    VALUES (1, 1, 3, now() - interval '3 hours', now() - interval '1 hour'),
        (1, 1, 4, now(), NULL);";
const CLOSE: &str = "UPDATE episode_leaks SET refused_at = now()";
const AIRS: &str = "UPDATE episodes SET air_date = (now() AT TIME ZONE 'UTC')::date
    WHERE episode_number = 3";

async fn server() -> Running {
    Running::beside(nobody(), SERIES).await
}

async fn ask(server: &Running, user: i32, (call, body): (&str, &str)) -> (u16, Value) {
    let answer = server.ask(call, &token(user), body).await;
    (answer.status, read(&answer.body))
}

/// What the entry says of the next episode and of how many there are.
fn next(entry: &Value) -> Value {
    let fields = [
        "next_episode",
        "next_air_date",
        "next_leaked",
        "episodes_aired",
        "episodes_left",
        "episodes_watched",
    ];
    json!(fields.map(|field| entry[field].clone()))
}

async fn mine(server: &Running, user: i32) -> Value {
    let (_, entries) = ask(server, user, ("GET /media", "")).await;
    entries[0].clone()
}

fn in_days(days: u64) -> Value {
    json!(Utc::now().date_naive() + Days::new(days))
}

#[tokio::test]
async fn it_is_next_only_for_whoever_shows_leaks() {
    let server = server().await;
    let day = in_days(5);
    assert_eq!(
        next(&mine(&server, PLAIN).await),
        json!([3, day, false, 2, 0, 2])
    );
    assert_eq!(
        next(&mine(&server, SHOWS).await),
        json!([3, day, true, 3, 1, 2])
    );
    let (_, one) = ask(&server, SHOWS, ("GET /media/2", "")).await;
    assert_eq!(next(&one), json!([3, day, true, 3, 1, 2]));
    let (_, keys) = ask(&server, SHOWS, ("GET /media/keys", "")).await;
    assert_eq!(keys[0]["episodes_left"], 1);
    // Closed, or once it airs, it is an episode like any other.
    server.schema.run(CLOSE).await;
    assert_eq!(
        next(&mine(&server, SHOWS).await),
        json!([3, day, false, 2, 0, 2])
    );
    server.schema.run(AIRS).await;
    for user in [PLAIN, SHOWS] {
        let today = in_days(0);
        assert_eq!(
            next(&mine(&server, user).await),
            json!([3, today, false, 3, 1, 2])
        );
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_setting_is_of_the_account_and_off_at_first() {
    let server = server().await;
    let shown =
        async |user| ask(&server, user, ("GET /auth/me", "")).await.1["shows_leaks"].clone();
    assert_eq!(shown(PLAIN).await, false);
    let on = r#"{"shows_leaks": true}"#;
    let (status, told) = ask(&server, PLAIN, ("PATCH /auth/profile", on)).await;
    assert_eq!(status, 200, "{told}");
    assert_eq!(shown(PLAIN).await, true);
    assert_eq!(mine(&server, PLAIN).await["next_leaked"], true);
    let (status, _) = ask(
        &server,
        PLAIN,
        ("PATCH /auth/profile", r#"{"shows_leaks": 3}"#),
    )
    .await;
    assert_eq!(status, 422);
    server.stop().await.remove().await;
}

/// Home's "watch next" has a series again once an episode is out for its owner.
#[tokio::test]
async fn home_has_it_only_for_whoever_shows_leaks() {
    let server = server().await;
    let shown = async |user| {
        let (_, list) = ask(&server, user, ("GET /media?order_by=last_watched", "")).await;
        list.as_array().expect("a list").len()
    };
    assert_eq!((shown(PLAIN).await, shown(SHOWS).await), (0, 1));
    server.schema.run(CLOSE).await;
    assert_eq!((shown(PLAIN).await, shown(SHOWS).await), (0, 0));
    server.schema.run(AIRS).await;
    assert_eq!((shown(PLAIN).await, shown(SHOWS).await), (1, 1));
    server.stop().await.remove().await;
}

const ONE: &str = "PUT /media/{}/episodes/1/3";
const BULK: &str = "POST /media/{}/episodes/bulk";

async fn marks(server: &Running, user: i32, (call, body): (&str, &str)) -> (u16, Value) {
    let call = call.replace("{}", &user.to_string());
    ask(server, user, (&call, body)).await
}

#[tokio::test]
async fn it_is_marked_only_by_whoever_shows_leaks() {
    let server = server().await;
    let these = r#"{"season": 1, "episodes": [1, 2, 3]}"#;
    let all = r#"{"season": 1, "episodes": [1, 2, 3, 4]}"#;
    let mut refusals = Vec::new();
    for sent in [(ONE, "{}"), (BULK, these)] {
        let (status, why) = marks(&server, PLAIN, sent).await;
        assert_eq!(status, 422, "{why}");
        refusals.push(why);
    }
    // The same is said as of an episode that didn't leak.
    server.schema.run(CLOSE).await;
    for (sent, why) in [(ONE, "{}"), (BULK, these)].into_iter().zip(refusals) {
        assert_eq!(marks(&server, PLAIN, sent).await, (422, why));
    }
    let open = "UPDATE episode_leaks SET refused_at = NULL";
    server.schema.run(open).await;
    let (status, why) = marks(&server, SHOWS, (BULK, all)).await;
    assert_eq!(status, 422, "the fourth only waits: {why}");
    let (status, _) = marks(&server, SHOWS, (BULK, these)).await;
    assert_eq!(status, 200);
    assert_eq!(
        next(&mine(&server, SHOWS).await),
        json!([4, in_days(12), false, 3, 0, 3])
    );
    server.stop().await.remove().await;
}

/// A season is graded once all of it that is out was watched, and what leaked is out for some.
#[tokio::test]
async fn a_season_with_a_leak_is_whole_once_that_is_watched_too() {
    let server = server().await;
    let grade = ("PUT /media/{}/seasons/1/rating", r#"{"rating": 80}"#);
    assert_eq!(marks(&server, PLAIN, grade).await.0, 200);
    let (status, why) = marks(&server, SHOWS, grade).await;
    assert_eq!(status, 409, "{why}");
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    assert_eq!(marks(&server, SHOWS, grade).await.0, 200);
    server.stop().await.remove().await;
}

/// Everything about an early watch goes on making sense whatever is changed afterwards.
#[tokio::test]
async fn what_was_watched_early_stays() {
    let server = server().await;
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    let status = mine(&server, SHOWS).await["status"].clone();
    assert_eq!(status, mine(&server, PLAIN).await["status"], "up to date");
    let off = "UPDATE users SET shows_leaks = false WHERE id = 2";
    for change in [off, CLOSE] {
        server.schema.run(change).await;
        let entry = mine(&server, SHOWS).await;
        assert_eq!(next(&entry), json!([4, in_days(12), false, 2, 0, 3]));
        assert_eq!(entry["status"], status);
    }
    // One before it is taken away: that one is left, and the early one doesn't stand for it.
    let (gone, _) = marks(
        &server,
        SHOWS,
        ("PUT /media/{}/episodes/1/2", r#"{"watched": false}"#),
    )
    .await;
    assert_eq!(gone, 200);
    let entry = mine(&server, SHOWS).await;
    assert_eq!(
        (&entry["episodes_left"], &entry["episodes_watched"]),
        (&json!(1), &json!(2))
    );
    server.schema.run(AIRS).await;
    let entry = mine(&server, SHOWS).await;
    assert_eq!(
        (&entry["episodes_aired"], &entry["episodes_left"]),
        (&json!(3), &json!(1))
    );
    server.stop().await.remove().await;
}

/// A finished series is filled in with what leaked, for whoever shows leaks.
#[tokio::test]
async fn a_series_finished_at_once_has_what_leaked_too() {
    let first = format!("{SERIES} DELETE FROM episode_watches; DELETE FROM media_items;");
    let server = Running::beside(nobody(), &first).await;
    let body = r#"{"media_type": "tv_show", "title_id": 1, "status": "completed"}"#;
    for (user, watched) in [(PLAIN, 2), (SHOWS, 3)] {
        let (status, entry) = ask(&server, user, ("POST /media", body)).await;
        assert_eq!(status, 201, "{entry}");
        assert_eq!(entry["episodes_watched"], watched);
        assert_eq!(entry["episodes_left"], 0);
    }
    server.stop().await.remove().await;
}

/// The entry of the second account as the first one sees it, in the library and in the feed.
async fn seen(server: &Running) -> (Value, Vec<Value>) {
    let (_, library) = ask(server, PLAIN, ("GET /users/2/media", "")).await;
    let (_, feed) = ask(server, PLAIN, ("GET /feed", "")).await;
    let feed = feed.as_array().expect("a list").iter();
    let whose = feed.map(|one| one["user_id"].clone()).collect();
    (library[0].clone(), whose)
}

#[tokio::test]
async fn others_hear_of_an_early_watch_once_it_airs() {
    let server = server().await;
    let (before, feed) = seen(&server).await;
    assert_eq!(feed.len(), 2);
    let shown = async || ask(&server, PLAIN, ("GET /feed", "")).await.1;
    let feed_before = shown().await;
    assert_eq!(next(&before), json!([3, in_days(5), false, 2, 0, 2]));
    assert_eq!(
        marks(&server, SHOWS, (ONE, r#"{"rating": 90}"#)).await.0,
        200
    );
    let (after, _) = seen(&server).await;
    assert_eq!(after, before);
    assert_eq!(shown().await, feed_before, "a row that goes tells too");
    let call = "GET /media/episode-ratings/show?title_id=1";
    let (status, grades) = ask(&server, PLAIN, (call, "")).await;
    assert_eq!(status, 200, "{grades}");
    assert!(!grades.to_string().contains("90"), "{grades}");
    server.schema.run(AIRS).await;
    let (after, feed) = seen(&server).await;
    assert_eq!(next(&after), json!([4, in_days(12), false, 3, 0, 3]));
    assert_eq!(feed, [2, 3]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_season_tells_when_an_episode_got_out() {
    let days = [
        json!("2020-01-01"),
        json!("2020-01-08"),
        in_days(5),
        in_days(12),
    ];
    let episode = |(place, day): (usize, &Value)| json!({"season_number": 1, "episode_number": place + 1, "name": "x", "air_date": day});
    let episodes: Vec<Value> = days.iter().enumerate().map(episode).collect();
    let season = json!({"season_number": 1, "episodes": episodes});
    let films = Catalogue::new(&[("/tv/5/season/1", season)]).await;
    let outside = catalogues((films.address(), films.address()));
    let server = Running::beside(outside, SERIES).await;
    let leaked = async |user| {
        let (status, list) = ask(&server, user, ("GET /catalog/1/seasons/1", "")).await;
        assert_eq!(status, 200, "{list}");
        let list = list.as_array().expect("a list").iter();
        let days: Vec<Value> = list.map(|one| one["leaked_at"].clone()).collect();
        days
    };
    assert_eq!(leaked(PLAIN).await, vec![Value::Null; 4]);
    let shown = leaked(SHOWS).await;
    let is_moment: Vec<bool> = shown.iter().map(Value::is_string).collect();
    assert_eq!(is_moment, [false, false, true, false]);
    server.schema.run(AIRS).await;
    assert_eq!(leaked(SHOWS).await, vec![Value::Null; 4], "it is just out");
    server.stop().await.remove().await;
}

/// The setting is turned off, or the leak was none: the early watch can still be graded and taken away.
#[tokio::test]
async fn what_was_marked_early_can_still_be_changed() {
    let server = server().await;
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    let these = r#"{"season": 1, "episodes": [1, 2, 3]}"#;
    let off = "UPDATE users SET shows_leaks = false WHERE id = 2";
    let grades = "SELECT rating::text FROM episode_watches WHERE media_item_id = 2 AND episode = 3";
    for (change, grade) in [(off, 70), (CLOSE, 80)] {
        server.schema.run(change).await;
        let body = format!(r#"{{"rating": {grade}}}"#);
        let (status, why) = marks(&server, SHOWS, (ONE, &body)).await;
        assert_eq!(status, 200, "{why}");
        assert_eq!(server.schema.lines(grades).await, [grade.to_string()]);
        let (status, why) = marks(&server, SHOWS, (BULK, these)).await;
        assert_eq!(status, 200, "{why}");
    }
    let gone = r#"{"watched": false}"#;
    assert_eq!(marks(&server, SHOWS, (ONE, gone)).await.0, 200);
    assert_eq!(mine(&server, SHOWS).await["episodes_watched"], 2);
    let (status, _) = marks(&server, SHOWS, (ONE, "{}")).await;
    assert_eq!(status, 422, "it isn't out for them any more");
    server.stop().await.remove().await;
}

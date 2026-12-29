/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:45.821517
+ Revised: 	2026/12/29 17:07:24.990638
*/

//! Badges: what the recorded contract can't show, since it has no watches that earn one.

use std::time::Duration;

use renar_test_database::TestSchema;
use serde_json::{Value, json};

use super::{asked, read, server, token};
use crate::running::Running;

const TAPPED: &str = include_str!("tapped.sql");
/// Account 1 was evaluated before, so everything it reaches now is news.
const KNOWN: &str = "SELECT setval('titles_id_seq', 100);
    INSERT INTO user_streaks (user_id, last_day, run_days, longest)
    VALUES (1, '2020-06-01', 1, 1);";
const PREMIUM: &str = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 1;";
const AWARDS: &str = "SELECT concat_ws('|', badge_code, coalesce(title_id::text, '-'), tier,
        to_char(earned_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), seen_at IS NULL)
    FROM user_badges ORDER BY id";
const NOTICES: &str = "SELECT concat_ws('|', kind, title, body) FROM notifications ORDER BY id";
/// Each level, and whether it is news: of those of one badge only the best is.
const GIVEN: [&str; 13] = [
    "on_air|20|1|2021-01-01 23:30|f",
    "on_air|20|2|2021-01-02 23:30|f",
    "on_air|20|3|2021-01-03 23:30|f",
    "on_air|20|4|2021-01-05 23:30|t",
    "on_air|22|1|2021-01-03 20:00|t",
    "binge|20|1|2021-01-02 23:30|t",
    "binge|21|1|2021-01-04 01:00|f",
    "binge|21|2|2021-01-04 02:00|f",
    "binge|21|3|2021-01-04 04:00|f",
    "binge|21|4|2021-01-04 07:00|t",
    "finale|-|1|2021-01-06 23:30|t",
    "daily_streak|-|3|2021-01-03 23:30|f",
    "daily_streak|-|7|2021-01-08 12:00|t",
];
const TOLD: [&str; 6] = [
    "badge_earned|Badge earned: On air|Larkhollow · Bronze complete",
    "badge_earned|Badge earned: On air|Only Specials · Unranked",
    "badge_earned|Badge earned: Binge|Larkhollow · Unranked",
    "badge_earned|Badge earned: Binge|Saltmarsh · Bronze",
    "badge_earned|Badge earned: Finale|Unranked",
    "badge_earned|Badge earned: Daily streak|Wood · 7 days in a row",
];
/// The shelf by the numbers of the badges, newest first.
const NEWEST: [i64; 13] = [13, 11, 4, 10, 9, 8, 7, 12, 3, 5, 6, 2, 1];

/// The same with some first.
fn led_by(first: [i64; 2]) -> Vec<i64> {
    let rest = NEWEST.into_iter().filter(|id| !first.contains(id));
    first.into_iter().chain(rest).collect()
}

/// Saves a watch through the library, which is what has badges worked out once it is answered.
async fn watch(server: &Running, title: &str) {
    let body = json!({"media_type": "film", "title": title, "status": "completed"});
    let added = server
        .ask("POST /media", &token(1), &body.to_string())
        .await;
    assert_eq!(added.status, 201, "{}", read(&added));
    server.settled().await;
}

async fn ended(server: Running, expected: [(&str, &[&str]); 2]) -> TestSchema {
    let schema = server.stop().await;
    for (query, lines) in expected {
        assert_eq!(schema.lines(query).await, lines, "{query}");
    }
    schema
}

#[tokio::test]
async fn saves_at_once_award_each_tier_once() {
    let server = server(&format!("{TAPPED}{KNOWN}")).await;
    tokio::join!(watch(&server, "One"), watch(&server, "Other"));
    let schema = ended(server, [(AWARDS, &GIVEN), (NOTICES, &TOLD)]).await;
    let streak = "SELECT concat_ws('|', run_days, longest) FROM user_streaks";
    assert_eq!(schema.lines(streak).await, ["1|8"]);
    schema.remove().await;
}

#[tokio::test]
async fn what_was_earned_before_badges_is_put_on_the_shelf_in_silence() {
    let server = server(&format!("{TAPPED}SELECT setval('titles_id_seq', 100);")).await;
    watch(&server, "One").await;
    let seen: Vec<String> = GIVEN.map(|line| line.replace("|t", "|f")).to_vec();
    let seen: Vec<&str> = seen.iter().map(String::as_str).collect();
    let schema = ended(server, [(AWARDS, &seen), (NOTICES, &[])]).await;
    schema.remove().await;
}

/// The last server stopped before it looked at these watches; nobody watches anything on the new one.
#[tokio::test]
async fn what_a_stopped_server_left_is_worked_out_by_the_next() {
    let left = "UPDATE badge_dues SET since = now() - interval '1 hour';";
    let server = server(&format!("{TAPPED}{KNOWN}{left}")).await;
    let waiting = "SELECT count(*)::text FROM badge_dues";
    let looked_at = async {
        while server.schema.lines(waiting).await != ["0"] {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let looked_at = tokio::time::timeout(Duration::from_secs(50), looked_at).await;
    looked_at.expect("it looks at them by itself");
    let schema = ended(server, [(AWARDS, &GIVEN), (NOTICES, &TOLD)]).await;
    schema.remove().await;
}

fn ids(badges: &Value) -> Vec<i64> {
    let list = badges.as_array().expect("a list");
    list.iter()
        .filter_map(|badge| badge["id"].as_i64())
        .collect()
}

#[tokio::test]
async fn the_shelf_its_cards_and_how_far_the_next_tiers_are() {
    let server = server(&format!("{TAPPED}{KNOWN}{PREMIUM}")).await;
    watch(&server, "One").await;
    let mine = asked(&server, ("GET /badges/mine", 1)).await;
    assert_eq!(ids(&mine["badges"]), NEWEST, "newest first");
    assert_eq!(mine["streak"], json!({"current": 1, "longest": 8}));
    let first = json!({"id": 13, "code": "daily_streak", "tier": 7, "count": 7, "rank": 2,
        "days": null, "top_tier": null, "is_complete": false,
        "earned_at": "2021-01-08T12:00:00Z", "title": null, "seen": false});
    assert_eq!(mine["badges"][0], first);
    let fields = |place: usize| {
        let badge = &mine["badges"][place];
        ["tier", "days", "top_tier", "is_complete", "rank"].map(|name| badge[name].clone())
    };
    // Larkhollow with all its six episodes, one level below that, and Saltmarsh, whose episodes have no day.
    assert_eq!(json!(fields(2)), json!([4, null, 4, true, null]));
    assert_eq!(json!(fields(8)), json!([3, null, 4, false, null]));
    assert_eq!(json!(fields(3)), json!([4, 1, 4, false, null]));
    // Only the levels with a card, from Silver up, in the order earned.
    let unseen = asked(&server, ("GET /badges/unseen", 1)).await;
    assert_eq!(ids(&unseen), Vec::<i64>::new());
    let higher = "INSERT INTO user_badges (id, user_id, badge_code, tier, earned_at)
        VALUES (90, 1, 'finale', 6, now()), (91, 1, 'daily_streak', 60, '2020-01-01Z'),
            (92, 1, 'daily_streak', 30, '2020-01-01Z');";
    server.schema.run(higher).await;
    let unseen = asked(&server, ("GET /badges/unseen", 1)).await;
    assert_eq!(ids(&unseen), [91, 90]);
    let progress = asked(&server, ("GET /badges/progress", 1)).await;
    let saltmarsh = json!({"id": 21, "title": "Saltmarsh"});
    // Neither show has episodes enough for another level.
    let expected = json!([
        {"code": "on_air", "count": 6, "next_threshold": null, "next_days": null,
         "title": {"id": 20, "title": "Larkhollow"}},
        {"code": "binge", "count": 11, "next_threshold": null, "next_days": null, "title": saltmarsh},
        {"code": "premiere_night", "count": 1, "next_threshold": 2, "next_days": null, "title": null},
        {"code": "finale", "count": 2, "next_threshold": 3, "next_days": null, "title": null},
        {"code": "time_traveller", "count": 0, "next_threshold": 1, "next_days": null, "title": null},
        {"code": "fresh_from_the_future", "count": 0, "next_threshold": 1, "next_days": null, "title": null},
        {"code": "daily_streak", "count": 1, "next_threshold": 14, "next_days": null, "title": null},
        {"code": "year", "count": 1, "next_threshold": 12, "next_days": null, "title": null}
    ]);
    assert_eq!(progress, expected);
    server.stop().await.remove().await;
}

async fn answered(server: &Running, (call, user): (&str, i32), body: &str) -> (u16, Value) {
    let answer = server.ask(call, &token(user), body).await;
    (answer.status, read(&answer))
}

#[tokio::test]
async fn a_card_and_the_showcase_are_their_owners_only() {
    let other = "UPDATE users SET premium_until = now() + interval '1 day' WHERE id = 2;";
    let server = server(&format!("{TAPPED}{KNOWN}{PREMIUM}{other}")).await;
    watch(&server, "One").await;
    let theirs = answered(&server, ("POST /badges/seen", 2), r#"{"ids": [4, 5]}"#).await;
    assert_eq!(theirs, (200, json!({"marked": 0, "ignored": 2})));
    let mine = answered(&server, ("POST /badges/seen", 1), r#"{"ids": [4, 4, 999]}"#).await;
    assert_eq!(mine, (200, json!({"marked": 1, "ignored": 1})));
    let refused = answered(
        &server,
        ("PUT /badges/showcase", 2),
        r#"{"badge_ids": [4]}"#,
    )
    .await;
    let not_earned = json!({"detail": "The showcase can only have badges you earned"});
    assert_eq!(refused, (422, not_earned));
    let twice = answered(
        &server,
        ("PUT /badges/showcase", 1),
        r#"{"badge_ids": [4, 4]}"#,
    )
    .await;
    let once = json!({"detail": "A badge can be in the showcase only once"});
    assert_eq!(twice, (422, once));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_showcase_is_seen_by_others_and_a_new_choice_replaces_it() {
    let server = server(&format!("{TAPPED}{KNOWN}{PREMIUM}")).await;
    watch(&server, "One").await;
    let (status, shelf) = answered(
        &server,
        ("PUT /badges/showcase", 1),
        r#"{"badge_ids": [2, 4]}"#,
    )
    .await;
    assert_eq!((status, ids(&shelf["badges"])), (200, led_by([2, 4])));
    let seen_by_others = asked(&server, ("GET /users/1/badges", 2)).await;
    assert_eq!(ids(&seen_by_others["badges"]), led_by([2, 4]));
    assert!(seen_by_others["badges"][0].get("seen").is_none());
    // Saved again with other places, over the old ones.
    let (status, shelf) = answered(
        &server,
        ("PUT /badges/showcase", 1),
        r#"{"badge_ids": [4, 2]}"#,
    )
    .await;
    assert_eq!((status, ids(&shelf["badges"])), (200, led_by([4, 2])));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn two_showcases_saved_at_once_leave_one_of_them() {
    let server = server(&format!("{TAPPED}{KNOWN}{PREMIUM}")).await;
    watch(&server, "One").await;
    let put = |body: &'static str| answered(&server, ("PUT /badges/showcase", 1), body);
    for _ in 0..5 {
        let (one, other) = tokio::join!(
            put(r#"{"badge_ids": [1, 2]}"#),
            put(r#"{"badge_ids": [2, 1]}"#)
        );
        assert_eq!((one.0, other.0), (200, 200));
    }
    let schema = server.stop().await;
    let places = "SELECT string_agg(showcase_position::text, ',' ORDER BY showcase_position)
        FROM user_badges";
    assert_eq!(schema.lines(places).await, ["1,2"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_shelf_is_hidden_from_the_blocked_and_of_a_suspended_account() {
    let block = "INSERT INTO user_blocks (blocker_id, blocked_id, created_at)
        VALUES (1, 2, now());";
    let server = server(block).await;
    for (path, user, status) in [
        ("GET /users/1/badges", 2, 404),
        ("GET /users/2/badges", 1, 404),
        ("GET /users/4/badges", 1, 410),
        ("GET /users/999/badges", 1, 404),
        ("GET /users/0/badges", 1, 422),
        ("GET /users/1/badges", 3, 200),
    ] {
        let answer = server.ask(path, &token(user), "").await;
        assert_eq!(answer.status, status, "{path} as {user}");
    }
    server.stop().await.remove().await;
}

/// It is still yesterday where their newest watch was, and tomorrow where a reader is.
#[tokio::test]
async fn a_streak_goes_on_by_the_clock_of_who_keeps_it() {
    let watch = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
            VALUES (20, 'film', 'The Amber Tide', now(), now());
        INSERT INTO media_items (id, user_id, title_id, status, is_favorite, episodes_watched,
                created_at, updated_at, last_watched_at)
            VALUES (20, 1, 20, 'completed', false, 0, now(), now(), now() - interval '1 day');
        INSERT INTO watch_events (media_item_id, watched_at, utc_offset_minutes, date_origin,
            is_initial) VALUES (20, now() - interval '1 day', -720, 'marked', true);
        DELETE FROM badge_dues;
        INSERT INTO user_streaks (user_id, last_day, run_days, longest)
            VALUES (1, (now() AT TIME ZONE 'UTC' - interval '36 hours')::date, 5, 8);";
    let server = server(watch).await;
    for offset in ["840", "0", "-720"] {
        let from = (token(2), offset);
        let from = (from.0.as_str(), from.1);
        let told = server.ask_there("GET /users/1/badges", from, "").await;
        let streak = &read(&told)["streak"];
        assert_eq!(*streak, json!({"current": 5, "longest": 8}), "{offset}");
    }
    server.stop().await.remove().await;
}

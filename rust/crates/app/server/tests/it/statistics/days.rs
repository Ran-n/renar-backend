/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 14:47:16.633406
+ Revised: 	2026/12/27 16:49:22.437174
*/

//! The days behind the daily streak: what each one holds and whether it counts.

use serde_json::{Value, json};

use super::{asked, read, server, token};

/// Account 1 marks a series, a film twice and a book it only began. Account 2 has a watch too.
const HISTORY: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at) VALUES
        (30, 'tv_show', 'Larkhollow', now(), now()), (31, 'film', 'The Amber Tide', now(), now()),
        (32, 'book', 'Paper Harbour', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, is_favorite, episodes_watched,
        last_watched_at, created_at, updated_at) VALUES
        (30, 1, 30, 'watching', false, 5, '2021-03-08T23:30:00Z', now(), now()),
        (31, 1, 31, 'completed', false, 0, '2021-03-20T12:00:00Z', now(), now()),
        (32, 1, 32, 'watching', false, 0, '2021-03-22T12:00:00Z', now(), now()),
        (33, 2, 30, 'watching', false, 1, '2021-03-10T12:00:00Z', now(), now());
    CREATE TEMP TABLE seen AS SELECT * FROM (VALUES
        (30, 1, '2021-03-01T23:30:00Z'::timestamptz, 60, 'marked'),
        (30, 2, '2021-03-02T12:00:00Z', 60, 'marked'),
        (30, 3, '2021-03-05T12:00:00Z', 0, 'bulk'),
        (30, 4, '2021-03-05T12:00:00Z', 0, 'bulk'),
        (30, 5, '2021-03-08T23:30:00Z', NULL, 'marked'),
        (33, 1, '2021-03-10T12:00:00Z', 0, 'marked')) AS v (item, episode, at, clock, origin);
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at, utc_offset_minutes,
        date_origin) SELECT item, 1, episode, at, clock, origin::dateorigin FROM seen;
    INSERT INTO watch_events (media_item_id, season, episode, watched_at, utc_offset_minutes,
        date_origin, is_initial)
        SELECT item, 1, episode, at, clock, origin::dateorigin, true FROM seen
        UNION ALL VALUES
            (31, NULL::int, NULL::int, '2021-02-10T12:00:00Z'::timestamptz, 0, 'marked'::dateorigin,
                true),
            (31, NULL, NULL, '2021-03-20T12:00:00Z', 0, 'edited', NULL),
            (32, NULL, NULL, '2021-03-22T12:00:00Z', 0, 'marked', true);
    DROP TABLE seen;";

/// A day that counts for the streak.
fn live(day: &str, watched: u32) -> Value {
    json!({"day": day, "watched": watched, "counts": true})
}

/// One that doesn't.
fn other(day: &str, watched: u32) -> Value {
    json!({"day": day, "watched": watched, "counts": false})
}

#[tokio::test]
async fn a_month_tells_what_each_day_holds_and_which_count() {
    let server = server(HISTORY).await;
    let march = "GET /badges/streak/days?from=2021-03-01&to=2021-03-31";
    let utc = asked(&server, (march, 1)).await;
    let film_again = other("2021-03-20", 1);
    let book_begun = live("2021-03-22", 0);
    let expected = json!({"earlier": true, "days": [
        live("2021-03-02", 2), other("2021-03-05", 2), live("2021-03-08", 1),
        film_again, book_begun
    ]});
    assert_eq!(utc, expected);
    // As many lines as the diary itself lists.
    let days = utc["days"].as_array().expect("days").iter();
    let lines: u64 = days.filter_map(|day| day["watched"].as_u64()).sum();
    let diary = asked(&server, ("GET /diary?from=2021-03-01&to=2021-03-31", 1)).await;
    let listed = diary.as_array().expect("a list").len();
    assert_eq!(usize::try_from(lines), Ok(listed));
    // The diary's line of a watch without a clock follows the caller's; the streak keeps UTC.
    let east = asked(&server, (&format!("{march}&utc_offset=60"), 1)).await;
    assert_eq!(east["days"][2], live("2021-03-08", 0));
    assert_eq!(east["days"][3], other("2021-03-09", 1));
    let theirs = asked(&server, (march, 2)).await;
    let expected = json!({"earlier": false, "days": [live("2021-03-10", 1)]});
    assert_eq!(theirs, expected);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn it_tells_whether_there_is_anything_earlier() {
    let server = server(HISTORY).await;
    let one = "GET /badges/streak/days?from=2021-02-10&to=2021-02-10";
    let first = json!({"earlier": false, "days": [live("2021-02-10", 0)]});
    assert_eq!(asked(&server, (one, 1)).await, first);
    let next = "GET /badges/streak/days?from=2021-02-11&to=2021-02-12";
    let quiet = json!({"earlier": true, "days": []});
    assert_eq!(asked(&server, (next, 1)).await, quiet);
    let nobodys = asked(&server, (one, 3)).await;
    assert_eq!(nobodys, json!({"earlier": false, "days": []}));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn only_a_short_span_in_order_is_answered() {
    let server = server("").await;
    for (query, status) in [
        ("from=2021-03-01&to=2021-04-11", 200),
        ("from=0001-01-01&to=0001-01-31", 200),
        ("from=9999-12-01&to=9999-12-31", 200),
        ("from=2021-03-01&to=2021-04-12", 422),
        ("from=2021-03-02&to=2021-03-01", 422),
        ("from=2021-03-01", 422),
        ("from=2021-02-30&to=2021-03-01", 422),
        ("from=2021-03-01&to=2021-03-02&utc_offset=841", 422),
    ] {
        let call = format!("GET /badges/streak/days?{query}");
        let answer = server.ask(&call, &token(1), "").await;
        assert_eq!(answer.status, status, "{query}: {}", read(&answer));
    }
    let stranger = server
        .ask(
            "GET /badges/streak/days?from=2021-03-01&to=2021-03-02",
            "",
            "",
        )
        .await;
    assert_eq!(stranger.status, 401);
    server.stop().await.remove().await;
}

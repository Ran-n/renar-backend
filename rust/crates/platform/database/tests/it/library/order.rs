/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.352308
+ Revised: 	2026/12/27 21:29:41.472264
*/

//! The home page's "watch next".

use chrono::{TimeZone, Utc};
use renar_platform_database::library::Listed;

use super::PEOPLE;
use crate::{done, made};

/// Five series of two episodes and a film. 1 was watched last; 2 has an episode that aired after
/// its owner last watched; 3 has one that aired before that; 4 is caught up; 5 was never watched;
/// 6 is a film. Entry 7 is another person's.
const SHELF: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        SELECT n, CASE WHEN n = 6 THEN 'film'::mediatype ELSE 'tv_show' END, 'T' || n, now(), now()
        FROM generate_series(1, 6) AS n;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT n, 1, e, CASE WHEN n = 2 AND e = 2 THEN date '2024-06-01' ELSE date '2020-01-01' END, now()
        FROM generate_series(1, 5) AS n, generate_series(1, 2) AS e;
    INSERT INTO media_items (id, user_id, title_id, status, current_season, current_episode,
            episodes_watched, pages_read, is_favorite, last_watched_at, created_at, updated_at)
        SELECT n, 1, n, 'watching', 1, CASE WHEN n = 4 THEN 2 ELSE 1 END, 1, 0, false,
            CASE n WHEN 1 THEN timestamptz '2025-01-01' WHEN 2 THEN '2023-01-01'
                WHEN 3 THEN '2024-01-01' WHEN 6 THEN '2022-01-01' END, now(), now()
        FROM generate_series(1, 6) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, pages_read,
            is_favorite, created_at, updated_at)
        VALUES (7, 2, 1, 'watching', 0, 0, false, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        SELECT n, 1, 1, '2019-01-01' FROM generate_series(1, 5) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        VALUES (4, 1, 2, '2026-01-01');";

#[tokio::test]
async fn the_last_watched_comes_first_then_what_is_new() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    schema.run(SHELF).await;
    let mut work = database.begin().await.expect("a transaction");
    let mine = Listed {
        user: 1,
        ..Listed::default()
    };
    let all = work.watch_next(&mine, (10, 0)).await.expect("a page");
    assert_eq!(all, [1, 2, 3, 6, 5]);
    let page = work.watch_next(&mine, (2, 2)).await.expect("a page");
    assert_eq!(page, [3, 6]);
    let found = work.entries(1, &[6, 7, 2]).await.expect("them");
    let found: Vec<i32> = found.iter().map(|entry| entry.id).collect();
    assert_eq!(found, [6, 2]);
    // Entries 4 and 5 have watches and no date yet; no date ever goes back.
    assert_eq!(work.restamp_last_watched(1).await.expect("it"), 2);
    assert_eq!(work.restamp_last_watched(1).await.expect("it"), 0);
    assert!(work.lock_list(5).await.is_ok_and(|is_there| !is_there));
    drop(work);
    done((schema, database)).await;
}

/// What an import leaves: 11 a dropped series, 12 a dropped film, 13 a planned film that was graded, each
/// with a watch and without a date of its own.
const IMPORTED: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (11, 'tv_show', 'A', now(), now()), (12, 'film', 'B', now(), now()),
            (13, 'film', 'C', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
            updated_at)
        VALUES (11, 1, 11, 'dropped', 1, false, now(), now()), (12, 1, 12, 'dropped', 0, false, now(), now()),
            (13, 1, 13, 'want_to_watch', 0, false, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at, utc_offset_minutes)
        VALUES (11, 1, 1, '2021-03-10 12:00Z', 60);
    INSERT INTO watch_events (media_item_id, watched_at, is_initial, date_origin)
        VALUES (12, '2021-03-11 12:00Z', true, 'marked'), (13, '2021-03-12 12:00Z', true, NULL);";

/// The days of the diary have the watches of an entry whose own date nobody set, and an import sets it
/// whatever the entry's status.
#[tokio::test]
async fn an_entry_without_a_date_has_its_watches_in_the_diary_and_gets_one() {
    let (schema, database) = made().await;
    schema.run(&format!("{PEOPLE}{IMPORTED}")).await;
    let mut work = database.begin().await.expect("a transaction");
    let day = |day| Utc.with_ymd_and_hms(2021, 3, day, 0, 0, 0).unwrap();
    let march = (day(1), day(31));
    let logged = work.logged_moments(1, march).await.expect("the log");
    assert_eq!(logged.len(), 1);
    let tapped = work.tapped_moments(1, march).await.expect("the taps");
    assert_eq!(tapped.len(), 1);
    assert_eq!(work.restamp_last_watched(1).await.expect("it"), 2);
    work.commit().await.expect("it is kept");
    let dates =
        "SELECT id || ' ' || coalesce((last_watched_at AT TIME ZONE 'UTC')::date::text, '-')
        FROM media_items ORDER BY id";
    assert_eq!(
        schema.lines(dates).await,
        ["11 2021-03-10", "12 2021-03-11", "13 -"]
    );
    done((schema, database)).await;
}

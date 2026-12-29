/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.808994
+ Revised: 	2026/12/29 15:33:59.269804
*/

//! The place in the ranking, the search for people, and who is due for badges.

use renar_platform_database::Database;
use renar_platform_database::statistics::Due;
use renar_test_database::TestSchema;

use crate::{done, made};

/// Four with the same minutes, of which one isn't confirmed and one is banned; one with more and one
/// with less.
const PEOPLE: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at,
        total_watch_minutes, email_confirmed, banned)
    VALUES (1, 'ana', 'ana', '1@example.com', 'x', '2026-01-03Z', 50, true, false),
        (2, 'Hannah', 'hannah', '2@example.com', 'x', '2026-01-02Z', 50, true, false),
        (3, 'joana', 'joana', '3@example.com', 'x', '2026-01-01Z', 50, false, false),
        (4, 'banana', 'banana', '4@example.com', 'x', '2026-01-01Z', 50, true, true),
        (5, 'cai', 'cai', '5@example.com', 'x', '2026-01-09Z', 80, true, false),
        (6, 'an_a', 'an_a', '6@example.com', 'x', '2026-01-01Z', 10, true, false);";

#[tokio::test]
async fn a_place_counts_those_with_more_and_the_older_of_equals() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    for (user, ahead) in [(5, 0), (2, 1), (1, 2), (6, 3)] {
        let place = work.ranking_place(user).await.expect("a place");
        assert_eq!((user, place.ahead), (user, ahead));
    }
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn people_are_found_by_a_part_of_their_name_the_shortest_first() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    for (text, found) in [
        ("ana", vec![1, 3]),
        ("ANNA", vec![2]),
        ("a", vec![1, 5, 6, 3, 2]),
        ("n_", vec![6]),
        ("%", vec![]),
        ("zzz", vec![]),
        // However it is spelt: with a Cyrillic letter, with a space, with a sign nobody sees.
        ("\u{430}na", vec![1, 3]),
        ("HAN NAH", vec![2]),
        ("jo\u{200b}ana", vec![3]),
        (" ", vec![]),
        ("\u{200b}", vec![]),
    ] {
        let people = work.search_accounts(99, text).await.expect("a search");
        assert_eq!(people, found, "{text}");
    }
    drop(work);
    done((schema, database)).await;
}

const WATCHES: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'One', now(), now()), (2, 'film', 'Two', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (1, 1, 1, 'watching', 0, false, now(), now());
    INSERT INTO watch_events (id, media_item_id, watched_at, date_origin)
        VALUES (7, 1, now(), 'imported'), (8, 1, now(), 'marked'), (9, 1, now(), 'marked');";

/// What a change of a history leaves to be looked at, and whether only the taps from then on are news.
async fn due_after(
    (schema, database): (&TestSchema, &Database),
    change: &str,
) -> Option<(Due, bool)> {
    schema.run(change).await;
    let mut work = database.begin().await.expect("a transaction");
    let due = work.badge_due(1).await.expect("a look");
    if due.is_some() {
        work.settle_badge_due(1).await.expect("it is done with");
    }
    work.commit().await.expect("it is kept");
    due.map(|waiting| (waiting.due, waiting.news_from.is_some()))
}

#[tokio::test]
async fn a_new_watch_is_due_by_itself_and_any_other_change_asks_for_everything() {
    let (schema, database) = made().await;
    schema.run(&format!("{PEOPLE}{WATCHES}")).await;
    let due = async |change: &str| due_after((&schema, &database), change).await;
    assert_eq!(due("SELECT 1").await, Some((Due::Since(8), false)));
    let add = "INSERT INTO watch_events (id, media_item_id, watched_at, date_origin) VALUES";
    let bulk = format!("{add} (10, 1, now(), 'bulk')");
    assert_eq!(due(&bulk).await, None, "it earns nothing");
    let graded = "UPDATE watch_events SET rating = 5, screen = 'tv' WHERE id = 9";
    assert_eq!(due(graded).await, None);
    let taps = format!("{add} (12, 1, now(), 'marked'); {add} (11, 1, now(), 'marked')");
    assert_eq!(due(&taps).await, Some((Due::Since(11), false)));
    for change in [
        "UPDATE watch_events SET date_origin = 'edited' WHERE id = 9",
        "UPDATE watch_events SET watched_at = '2020-01-01Z' WHERE id = 8",
        "DELETE FROM watch_events WHERE id = 8",
        "UPDATE media_items SET title_id = 2",
        &format!("DELETE FROM watch_events WHERE id = 11; {add} (13, 1, now(), 'marked')"),
    ] {
        assert_eq!(
            due(change).await,
            Some((Due::Everything, false)),
            "{change}"
        );
    }
    done((schema, database)).await;
}

#[tokio::test]
async fn what_was_brought_asks_for_everything_and_is_no_news() {
    let (schema, database) = made().await;
    schema.run(&format!("{PEOPLE}{WATCHES}")).await;
    let due = async |change: &str| due_after((&schema, &database), change).await;
    assert_eq!(due("SELECT 1").await, Some((Due::Since(8), false)));
    let add =
        "INSERT INTO episode_watches (media_item_id, season, episode, watched_at, date_origin,
        from_export) VALUES";
    for ours in [
        "(1, 1, 1, now(), 'marked', NULL)",
        "(1, 1, 2, now(), 'assumed', NULL)",
        "(1, 1, 3, now(), 'imported', true)",
    ] {
        assert_eq!(due(&format!("{add} {ours}")).await, None, "{ours}");
    }
    // What was brought counts, but only what is tapped from then on is news.
    for change in [
        &format!("{add} (1, 1, 4, now(), 'imported', NULL), (1, 1, 5, now(), NULL, NULL)"),
        "UPDATE episode_watches SET watched_at = '2020-01-01Z' WHERE episode = 4",
        "UPDATE episode_watches SET date_origin = 'edited' WHERE episode = 4",
        "DELETE FROM episode_watches WHERE episode = 5",
    ] {
        assert_eq!(due(change).await, Some((Due::Everything, true)), "{change}");
    }
    done((schema, database)).await;
}

/// Whoever evaluates holds the account and must not wait for a watch that waits for the account.
#[tokio::test]
async fn a_watch_that_isnt_kept_yet_is_left_for_later() {
    let (schema, database) = made().await;
    schema.run(&format!("{PEOPLE}{WATCHES}")).await;
    let writer = schema
        .stay(
            "BEGIN; INSERT INTO watch_events (media_item_id, watched_at, date_origin)
            VALUES (1, now(), 'marked')",
        )
        .await;
    let mut work = database.begin().await.expect("a transaction");
    assert_eq!(work.badge_due(1).await, Ok(None));
    drop((work, writer));
    done((schema, database)).await;
}

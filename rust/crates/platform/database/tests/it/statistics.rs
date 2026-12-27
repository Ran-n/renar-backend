/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.808994
+ Revised: 	2026/12/27 18:07:55.318874
*/

//! The place in the ranking and the search for people.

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
    ] {
        let people = work.search_accounts(99, text).await.expect("a search");
        assert_eq!(people, found, "{text}");
    }
    drop(work);
    done((schema, database)).await;
}

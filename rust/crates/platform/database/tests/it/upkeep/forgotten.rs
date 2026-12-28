/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 01:00:15.276756
+ Revised: 	2026/12/28 01:00:15.276756
*/

//! What is kept only for a time, and what waits to be looked at.

use chrono::{TimeDelta, Utc};

use crate::{done, made};

const OLD: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now());
    INSERT INTO email_confirmation_codes (user_id, code_hash, purpose, created_at, expires_at, consumed_at)
        VALUES (1, 'spent', 'x', now(), now() - interval '2 days', now()),
            (1, 'expired', 'x', now(), now() - interval '2 days', NULL),
            (1, 'fresh', 'x', now(), now() - interval '1 hour', now()),
            (1, 'usable', 'x', now(), now() + interval '1 hour', NULL);
    INSERT INTO login_events (user_id, created_at)
        SELECT 1, now() - interval '401 days' FROM generate_series(1, 10001);
    INSERT INTO login_events (user_id, created_at) VALUES (1, now() - interval '399 days');
    INSERT INTO request_days (user_id, day, count)
        SELECT 1, current_date - n, 1 FROM generate_series(390, 410) n;";

#[tokio::test]
async fn codes_and_old_activity_are_forgotten_and_the_rest_is_kept() {
    let (schema, database) = made().await;
    schema.run(OLD).await;
    let ago = |days| Utc::now() - TimeDelta::days(days);
    assert_eq!(database.forget_codes(ago(1)).await, Ok(2));
    let codes = "SELECT code_hash FROM email_confirmation_codes ORDER BY 1";
    assert_eq!(schema.lines(codes).await, ["fresh", "usable"]);
    // More sign-ins than go in one step.
    assert_eq!(database.forget_activity(ago(400)).await, Ok((10_001, 10)));
    let left = "SELECT (SELECT count(*) FROM login_events) || ' ' || count(*) FROM request_days";
    assert_eq!(schema.lines(left).await, ["1 11"]);
    done((schema, database)).await;
}

const BOOKS: &str = "INSERT INTO titles (id, media_type, title, openlibrary_work_id, created_at,
            updated_at)
        VALUES (1, 'book', 'One', 'OL1W', now(), now()), (2, 'book', 'Two', 'OL2W', now(), now()),
            (3, 'film', 'Three', NULL, now(), now());
    INSERT INTO editions (id, title_id, openlibrary_edition_id) VALUES (1, 1, 'OL1M');
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
            updated_at)
        SELECT n, 1, n, 'watching', 0, false, now(), now() FROM generate_series(1, 3) n;";

/// Only books wait for an edition, until one is found or is known not to be.
#[tokio::test]
async fn a_book_waits_for_its_edition_until_somebody_looked() {
    let (schema, database) = made().await;
    schema.run(&format!("{OLD}{BOOKS}")).await;
    let waiting = async || {
        let mut work = database.begin().await.expect("a transaction");
        let books = work.waiting_books(9).await.expect("books");
        books.iter().map(|book| book.entry).collect::<Vec<_>>()
    };
    assert_eq!(waiting().await, [1, 2]);
    let mut work = database.begin().await.expect("a transaction");
    for (entry, edition) in [(1, Some(1)), (2, None)] {
        let settled = work.settle_edition(entry, (edition, "guess")).await;
        settled.expect("it is settled");
    }
    work.commit().await.expect("it is kept");
    assert_eq!(waiting().await, [0; 0]);
    let again = "UPDATE media_items SET edition_id = NULL, edition_source = NULL WHERE id = 1";
    schema.run(again).await;
    assert_eq!(waiting().await, [1]);
    done((schema, database)).await;
}

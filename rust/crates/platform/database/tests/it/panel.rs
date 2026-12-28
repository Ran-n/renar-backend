/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:50.662805
+ Revised: 	2026/12/28 09:32:43.382603
*/

//! What the panel counts: small tables whole, large ones from a part.

use crate::{done, made, until_one_waits_for};

const CALLED: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 5) AS n;
    INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
    SELECT n, 'GET', '/a', n, now() FROM generate_series(1, 5) AS n;
    INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
        VALUES (NULL, 'GET', '/a', 9, now()), (1, 'GET', '/b', 3, now());";

#[tokio::test]
async fn a_route_tells_all_its_callers_and_shows_the_busiest() {
    let (schema, database) = made().await;
    schema.run(CALLED).await;
    let mut work = database.begin().await.expect("a transaction");
    let route = ("GET", "/a");
    let usage = work.route_usage(route).await.expect("a look");
    assert_eq!((usage.count, usage.callers), (24, 6));
    let callers = work.callers(route, 2).await.expect("callers");
    let callers: Vec<_> = callers.iter().map(|one| (one.user_id, one.count)).collect();
    assert_eq!(callers, [(None, 9), (Some(5), 5)]);
    let nothing = work.route_usage(("GET", "/c")).await.expect("a look");
    assert_eq!((nothing.count, nothing.callers), (0, 0));
    let site = work.site_usage().await.expect("the totals");
    assert_eq!((site.requests, site.endpoints, site.users), (27, 2, 5));
    assert!(!site.is_estimate);
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_large_table_is_counted_from_a_part_and_says_so() {
    let (schema, database) = made().await;
    let many = "INSERT INTO login_events (user_id, created_at)
            SELECT 1, now() FROM generate_series(1, 200000);
        INSERT INTO titles (id, media_type, title, created_at, updated_at)
            VALUES (1, 'film', 'Larkhollow', now(), now());
        INSERT INTO comments (user_id, title_id, text, created_at)
            SELECT 1, 1, 'Salt.', now() FROM generate_series(1, 100000);
        ANALYZE login_events; ANALYZE comments;";
    schema.run(&format!("{CALLED}{many}")).await;
    let mut work = database.begin().await.expect("a transaction");
    let site = work.site_usage().await.expect("the totals");
    assert!(site.is_estimate);
    assert!((150_000..250_000).contains(&site.logins), "{}", site.logins);
    let list = work.site_totals().await.expect("the totals");
    assert!(list.is_estimate);
    assert!(
        (75_000..125_000).contains(&list.comments),
        "{}",
        list.comments
    );
    // What is small beside them is counted whole.
    assert_eq!((site.users, list.users, list.items), (5, 5, 0));
    drop(work);
    done((schema, database)).await;
}

/// What the panel counts of the accounts doesn't grow with them: the sign-ups of the last days are
/// found by an index, and who is still to be told of new texts is estimated.
#[tokio::test]
async fn very_many_accounts_are_counted_from_a_few() {
    let (schema, database) = made().await;
    let many = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
            SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x',
                CASE WHEN n > 100000 THEN now() ELSE '2020-01-01' END
            FROM generate_series(1, 100100) n;
        ANALYZE users;";
    schema.run(many).await;
    let plan = "EXPLAIN SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*)
        FROM users WHERE created_at >= now() - interval '30 days' GROUP BY day";
    let plan = schema.lines(plan).await.join("\n");
    assert!(plan.contains("ix_users_created_at"), "{plan}");
    let mut work = database.begin().await.expect("a transaction");
    let dated = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).expect("a day");
    let untold = work.count_untold(dated).await.expect("a count");
    assert!(untold.is_estimate && untold.mails == 0);
    let about = 75_000..125_000;
    assert!(about.contains(&untold.accounts), "{untold:?}");
    drop(work);
    done((schema, database)).await;
}

/// The first account was written last, so it lies behind the others in the table: read as they lie,
/// they would be held before it.
#[tokio::test]
async fn confirming_everyone_holds_the_accounts_by_number() {
    let (schema, database) = made().await;
    schema.run(CALLED).await;
    schema
        .run("UPDATE users SET language = language WHERE id = 1")
        .await;
    let account = "BEGIN; SELECT FROM users WHERE id = 1 FOR UPDATE";
    let mut held = schema.stay(account).await;
    let mut work = database.begin().await.expect("a transaction");
    let let_go = async {
        until_one_waits_for(&schema, "users").await;
        let mut other = schema.stay("SELECT 1").await;
        let last = "SELECT FROM users WHERE id = 5 FOR UPDATE NOWAIT";
        let is_free = other.tries(last).await;
        assert!(held.tries("COMMIT").await, "the account is let go");
        assert!(is_free, "the last account is held before the first");
    };
    let (confirmed, ()) = tokio::join!(work.confirm_all_addresses(), let_go);
    assert_eq!(confirmed.expect("they are confirmed"), 5);
    work.commit().await.expect("it is kept");
    let waiting = "SELECT id::text FROM users
        WHERE NOT (email_confirmed AND email_confirmation_bypassed)";
    assert!(schema.lines(waiting).await.is_empty());
    done((schema, database)).await;
}

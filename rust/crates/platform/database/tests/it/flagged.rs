/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:41:29.782725
+ Revised: 	2026/12/28 04:41:29.782725
*/

//! The comments that moderators work through.

use crate::{done, made};

/// Account 1 wrote comments 1 to 700, one a minute, and 701 is a placeholder. 3 and 5 are reported, and
/// account 4 is suspended.
const WRITTEN: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at, banned)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now(), n = 4 FROM generate_series(1, 4) AS n;
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Larkhollow', now(), now());
    INSERT INTO comments (id, user_id, title_id, text, created_at)
    SELECT n, CASE WHEN n = 700 THEN 2 WHEN n < 700 THEN 1 END, 1, CASE WHEN n < 701 THEN 'Salt.' ELSE '' END, now() + make_interval(mins => n)
    FROM generate_series(1, 701) AS n;
    INSERT INTO comment_reports (comment_id, user_id, reason, created_at)
        VALUES (3, 2, 'old', now()), (5, 2, 'rude', now()), (5, 3, '', now());
    INSERT INTO comment_likes (comment_id, user_id, value) VALUES (5, 2, 1), (5, 3, -1), (5, 4, 1);";

#[tokio::test]
async fn the_reported_ones_come_first_and_then_the_newest() {
    let (schema, database) = made().await;
    schema.run(WRITTEN).await;
    let mut work = database.begin().await.expect("a transaction");
    let found = work.flagged_comments(None).await.expect("a look");
    let shown: Vec<_> = found
        .comments
        .iter()
        .map(|one| (one.id, one.reports))
        .collect();
    assert_eq!(shown[..4], [(5, 2), (3, 1), (700, 0), (699, 0)]);
    assert_eq!((shown.len(), found.total), (500, 700));
    assert!(!found.is_estimate);
    let found = work.flagged_comments(Some(1)).await.expect("a look");
    let shown: Vec<_> = found
        .comments
        .iter()
        .map(|one| (one.id, one.reports))
        .collect();
    assert_eq!(shown[..3], [(5, 2), (3, 1), (699, 0)]);
    assert_eq!((shown.len(), found.total), (500, 699));
    let found = work.flagged_comments(Some(2)).await.expect("a look");
    assert_eq!((found.comments.len(), found.total), (1, 1));
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_dislike_and_a_suspended_account_are_no_like() {
    let (schema, database) = made().await;
    schema.run(WRITTEN).await;
    let mut work = database.begin().await.expect("a transaction");
    let found = work.flagged_comments(None).await.expect("a look");
    assert_eq!((found.comments[0].id, found.comments[0].likes), (5, 1));
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn very_many_are_counted_from_a_part_and_those_of_one_account_whole() {
    let (schema, database) = made().await;
    let many = "INSERT INTO comments (id, user_id, title_id, text, created_at)
            SELECT n, 2, 1, 'Salt.', now() FROM generate_series(1001, 100000) AS n;
        ANALYZE comments;";
    schema.run(&format!("{WRITTEN}{many}")).await;
    let mut work = database.begin().await.expect("a transaction");
    let found = work.flagged_comments(None).await.expect("a look");
    assert!(found.is_estimate);
    assert!((75_000..125_000).contains(&found.total), "{}", found.total);
    let shown: Vec<_> = found.comments.iter().map(|one| one.id).collect();
    assert_eq!((shown.len(), &shown[..3]), (500, &[5, 3, 700][..]));
    let found = work.flagged_comments(Some(1)).await.expect("a look");
    assert_eq!((found.total, found.is_estimate), (699, false));
    drop(work);
    done((schema, database)).await;
}

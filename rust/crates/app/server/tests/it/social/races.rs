/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:14.714988
+ Revised: 	2026/12/25 17:08:54.745353
*/

//! Two requests at the same moment.

use super::*;

/// Both requests at once, their statuses in order.
async fn both(server: &Running, one: (i32, &str, &str), other: (i32, &str, &str)) -> Vec<u16> {
    let (first, second) = tokio::join!(
        ask(server, one.0, (one.1, one.2)),
        ask(server, other.0, (other.1, other.2)),
    );
    let mut statuses = vec![first.0, second.0];
    statuses.sort_unstable();
    statuses
}

async fn count(server: &Running, query: &str) -> Vec<String> {
    server.schema.lines(query).await
}

#[tokio::test]
async fn two_taps_leave_one_of_each() {
    let server = server().await;
    let mine = comment(&server, PLAIN, None).await;
    let follow = format!("POST /users/{FULL}/follow");
    let like = format!("POST /comments/{mine}/like");
    let report = format!("POST /comments/{mine}/report");
    let block = format!("POST /users/{OTHER}/block");
    for (user, call) in [
        (PLAIN, &follow),
        (FULL, &like),
        (FULL, &report),
        (PLAIN, &block),
    ] {
        let twice = (user, call.as_str(), "");
        assert_eq!(both(&server, twice, twice).await, [204, 204], "{call}");
    }
    let kept = "SELECT (SELECT count(*) FROM follows) || ' ' ||
        (SELECT count(*) FROM comment_likes) || ' ' || (SELECT count(*) FROM comment_reports)
        || ' ' || (SELECT count(*) FROM user_blocks)";
    assert_eq!(count(&server, kept).await, ["1 1 1 1"]);
    let review = (
        FULL,
        "POST /media/reviews?title_id=1",
        r#"{"text": "a", "rating": 1}"#,
    );
    assert_eq!(both(&server, review, review).await, [201, 409]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_follow_never_outlives_a_block_made_at_the_same_moment() {
    let server = server().await;
    let follow = format!("POST /users/{FULL}/follow");
    let block = format!("POST /users/{PLAIN}/block");
    let unblock = format!("DELETE /users/{PLAIN}/block");
    for _ in 0..10 {
        let statuses = both(&server, (PLAIN, &follow, ""), (FULL, &block, "")).await;
        assert!(
            statuses == [204, 204] || statuses == [204, 404],
            "{statuses:?}"
        );
        let follows = "SELECT count(*)::text FROM follows";
        assert_eq!(count(&server, follows).await, ["0"]);
        assert_eq!(status(&server, FULL, &unblock).await, 204);
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_reply_and_the_deletion_of_its_parent_leave_nothing_hanging() {
    let server = server().await;
    for _ in 0..10 {
        let top = comment(&server, PLAIN, None).await;
        let delete = format!("DELETE /comments/{top}");
        let reply =
            format!(r#"{{"media_type": "film", "title_id": 1, "text": "hi", "parent_id": {top}}}"#);
        let statuses = both(
            &server,
            (PLAIN, &delete, ""),
            (FULL, "POST /comments", &reply),
        )
        .await;
        assert!(
            statuses == [201, 204] || statuses == [204, 404],
            "{statuses:?}"
        );
        let left = "SELECT count(*)::text FROM comments";
        assert_eq!(count(&server, left).await, ["0"]);
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn two_last_replies_deleted_at_once_take_the_placeholder() {
    let server = server().await;
    for _ in 0..10 {
        let top = comment(&server, OTHER, None).await;
        let one = comment(&server, PLAIN, Some(top)).await;
        let other = comment(&server, FULL, Some(top)).await;
        let blank = format!("UPDATE comments SET user_id = NULL, text = '' WHERE id = {top}");
        server.schema.run(&blank).await;
        let one = format!("DELETE /comments/{one}");
        let other = format!("DELETE /comments/{other}");
        let statuses = both(&server, (PLAIN, &one, ""), (FULL, &other, "")).await;
        assert_eq!(statuses, [204, 204]);
        let left = "SELECT count(*)::text FROM comments";
        assert_eq!(count(&server, left).await, ["0"]);
    }
    server.stop().await.remove().await;
}

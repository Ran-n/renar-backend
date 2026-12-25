/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:14.779628
+ Revised: 	2026/12/25 17:08:54.809786
*/

//! Threads, placeholders and reviewers: what the recorded cases don't reach.

use serde_json::{Value, json};

use super::*;

async fn thread(server: &Running, reader: i32) -> Value {
    ask(server, reader, ("GET /comments?title_id=1", ""))
        .await
        .1
}

/// Leaves a comment as a deleted account's: no writer and no text.
async fn blank(server: &Running, comment: i64) {
    let blank = format!("UPDATE comments SET user_id = NULL, text = '' WHERE id = {comment}");
    server.schema.run(&blank).await;
}

#[tokio::test]
async fn the_ninth_level_is_refused() {
    let server = server().await;
    let mut parent = None;
    for _ in 0..8 {
        parent = Some(comment(&server, PLAIN, parent).await);
    }
    let body = format!(
        r#"{{"media_type": "film", "title_id": 1, "text": "deep", "parent_id": {}}}"#,
        parent.expect("eight were written")
    );
    let (status, refused) = ask(&server, FULL, ("POST /comments", &body)).await;
    let detail = json!({"detail": "Reply nesting limit reached"});
    assert_eq!((status, refused), (422, detail));
    server.stop().await.remove().await;
}

/// A placeholder shows no one, and nothing can be done to it.
async fn assert_says_nothing(server: &Running, top: i64) {
    let first = thread(server, PLAIN).await[0].clone();
    let shown = json!([
        first["user_id"],
        first["username"],
        first["text"],
        first["is_reviewer"],
        first["badge"],
        first["mine"]
    ]);
    assert_eq!(shown, json!([null, null, "", false, null, false]));
    for action in ["like", "report"] {
        let call = format!("POST /comments/{top}/{action}");
        assert_eq!(status(server, PLAIN, &call).await, 404);
    }
    let answer =
        format!(r#"{{"media_type": "film", "title_id": 1, "text": "hi", "parent_id": {top}}}"#);
    assert_eq!(ask(server, PLAIN, ("POST /comments", &answer)).await.0, 404);
    let delete = format!("DELETE /comments/{top}");
    assert_eq!(status(server, PLAIN, &delete).await, 404);
}

#[tokio::test]
async fn a_placeholder_holds_replies_and_goes_with_the_last() {
    let server = server().await;
    let top = comment(&server, OTHER, None).await;
    let middle = comment(&server, OTHER, Some(top)).await;
    let mine = comment(&server, PLAIN, Some(middle)).await;
    let beside = comment(&server, FULL, Some(middle)).await;
    blank(&server, top).await;
    blank(&server, middle).await;
    assert_says_nothing(&server, top).await;
    let block = format!("POST /users/{FULL}/block");
    assert_eq!(status(&server, PLAIN, &block).await, 204);
    let replies = thread(&server, PLAIN).await[0]["replies"][0]["replies"].clone();
    assert_eq!(each(&replies, "id"), [json!(mine)]);
    let delete = format!("DELETE /comments/{mine}");
    assert_eq!(status(&server, PLAIN, &delete).await, 204);
    assert_eq!(
        thread(&server, OTHER).await.as_array().map(Vec::len),
        Some(1)
    );
    let delete = format!("DELETE /comments/{beside}");
    assert_eq!(status(&server, FULL, &delete).await, 204);
    assert_eq!(thread(&server, OTHER).await, json!([]));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn deleting_a_comment_takes_the_replies_of_others_and_their_reactions() {
    let server = server().await;
    let top = comment(&server, PLAIN, None).await;
    let reply = comment(&server, FULL, Some(top)).await;
    let like = format!("POST /comments/{reply}/like");
    assert_eq!(status(&server, OTHER, &like).await, 204);
    let report = format!("POST /comments/{reply}/report");
    assert_eq!(status(&server, OTHER, &report).await, 204);
    let delete = format!("DELETE /comments/{top}");
    assert_eq!(status(&server, FULL, &delete).await, 404);
    assert_eq!(status(&server, PLAIN, &delete).await, 204);
    let schema = server.stop().await;
    let left = "SELECT (SELECT count(*) FROM comments) || ' ' ||
        (SELECT count(*) FROM comment_likes) || ' ' || (SELECT count(*) FROM comment_reports)";
    assert_eq!(schema.lines(left).await, ["0 0 0"]);
    schema.remove().await;
}

#[tokio::test]
async fn an_episodes_thread_tells_who_saw_that_episode() {
    let server = server().await;
    server
        .schema
        .run(&format!(
            "INSERT INTO media_items (id, user_id, title_id, status, rating, episodes_watched,
                is_favorite, pages_read, created_at, updated_at)
            VALUES (50, {PLAIN}, 2, 'watching', 90, 1, false, 0, now(), now()),
                (51, {FULL}, 2, 'want_to_watch', 20, 0, false, 0, now(), now());
            INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at)
            VALUES (50, 1, 1, 60, now());"
        ))
        .await;
    let episode =
        r#"{"media_type": "tv_show", "title_id": 2, "season": 1, "episode": 1, "text": "a"}"#;
    let whole = r#"{"media_type": "tv_show", "title_id": 2, "text": "b"}"#;
    let facts = |one: &Value| (one["seen_by_author"].clone(), one["author_rating"].clone());
    for (user, body, expected) in [
        (PLAIN, episode, (json!(true), json!(60))),
        (FULL, episode, (json!(false), json!(null))),
        (PLAIN, whole, (json!(true), json!(90))),
        (FULL, whole, (json!(false), json!(20))),
        (OTHER, whole, (json!(false), json!(null))),
    ] {
        let (status, written) = ask(&server, user, ("POST /comments", body)).await;
        assert_eq!((status, facts(&written)), (201, expected), "{user} {body}");
    }
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_reviewer_taken_off_the_list_may_delete_but_not_rewrite() {
    let server = server().await;
    let body = r#"{"text": "Slow.", "rating": 70}"#;
    let (_, review) = ask(&server, FULL, ("POST /media/reviews?title_id=1", body)).await;
    let path = format!("/media/reviews/{}", review["id"]);
    let (_, same) = ask(&server, FULL, (&format!("PATCH {path}"), body)).await;
    assert_eq!(same["updated_at"], review["updated_at"]);
    server.schema.run("DELETE FROM review_whitelist").await;
    let edit = format!("PATCH {path}");
    assert_eq!(ask(&server, FULL, (&edit, body)).await.0, 403);
    let delete = format!("DELETE {path}");
    assert_eq!(status(&server, PLAIN, &delete).await, 404);
    assert_eq!(status(&server, FULL, &delete).await, 204);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_number_too_large_for_its_column_is_unstorable() {
    let server = server().await;
    let beyond = i64::from(i32::MAX) + 1;
    for call in [
        format!("POST /users/{beyond}/block"),
        format!("DELETE /users/{beyond}/block"),
        format!("DELETE /comments/{beyond}"),
        format!("POST /comments/{beyond}/like"),
        format!("POST /media/reviews/{beyond}/report"),
        format!("POST /notifications/{beyond}/read"),
        format!("DELETE /notifications/{beyond}"),
    ] {
        assert_eq!(status(&server, PLAIN, &call).await, 422, "{call}");
    }
    let bounded = format!("GET /users/{beyond}");
    let (code, refused) = ask(&server, PLAIN, (&bounded, "")).await;
    assert_eq!(
        (code, &refused["detail"][0]["type"]),
        (422, &json!("less_than_equal"))
    );
    let suspended = format!("GET /users/{SUSPENDED}");
    assert_eq!(status(&server, PLAIN, &suspended).await, 410);
    server.stop().await.remove().await;
}

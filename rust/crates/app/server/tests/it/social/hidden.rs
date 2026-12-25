/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:14.645785
+ Revised: 	2026/12/25 17:08:54.686275
*/

//! What a block and a suspension hide, asked from both sides.

use serde_json::{Value, json};

use super::*;

const REVIEW: &str = r#"{"text": "Slow, then not.", "rating": 70}"#;

/// Everything the other account could be seen by.
async fn sight(server: &Running, reader: i32, other: i32) -> Value {
    let get = async |call: &str| ask(server, reader, (call, "")).await;
    let (profile, _) = get(&format!("GET /users/{other}")).await;
    let (library, _) = get(&format!("GET /users/{other}/media")).await;
    let (followers, _) = get(&format!("GET /users/{other}/followers")).await;
    let (_, search) = get("GET /users/search?q=seed_").await;
    let (_, feed) = get("GET /feed").await;
    let (_, thread) = get("GET /comments?title_id=1").await;
    let (_, reviews) = get("GET /media/reviews?title_id=1").await;
    let found = each(&search, "id").contains(&json!(other));
    json!({
        "profile": profile, "library": library, "followers": followers, "found": found,
        "feed": each(&feed, "user_id"), "thread": each(&thread, "user_id"),
        "reviews": each(&reviews, "user_id"),
    })
}

/// The two accounts follow each other, have the film and comment on it; one reviews it.
async fn acquainted(server: &Running) -> (i64, i64) {
    let added = r#"{"media_type": "film", "title_id": 1, "status": "completed"}"#;
    for (user, other) in [(PLAIN, FULL), (FULL, PLAIN)] {
        let follow = format!("POST /users/{other}/follow");
        assert_eq!(status(server, user, &follow).await, 204);
        assert_eq!(ask(server, user, ("POST /media", added)).await.0, 201);
    }
    let (written, review) = ask(server, FULL, ("POST /media/reviews?title_id=1", REVIEW)).await;
    assert_eq!(written, 201, "{review}");
    let theirs = comment(server, FULL, None).await;
    (theirs, review["id"].as_i64().expect("a number"))
}

fn open_to(other: i32) -> Value {
    json!({
        "profile": 200, "library": 200, "followers": 200, "found": true, "feed": [other],
        "thread": [FULL], "reviews": [FULL],
    })
}

/// What can be done to another's comment and review.
async fn touches(server: &Running, user: i32, (comment, review): (i64, i64)) -> Vec<u16> {
    let mut statuses = Vec::new();
    for path in [
        format!("/comments/{comment}"),
        format!("/media/reviews/{review}"),
    ] {
        for action in ["like", "dislike", "report"] {
            let call = format!("POST {path}/{action}");
            statuses.push(status(server, user, &call).await);
        }
    }
    let body =
        format!(r#"{{"media_type": "film", "title_id": 1, "text": "hi", "parent_id": {comment}}}"#);
    statuses.push(ask(server, user, ("POST /comments", &body)).await.0);
    statuses
}

#[tokio::test]
async fn a_block_hides_each_from_the_other_and_unblocking_shows_them_again() {
    let server = server().await;
    let theirs = acquainted(&server).await;
    assert_eq!(sight(&server, PLAIN, FULL).await, open_to(FULL));
    let block = format!("POST /users/{FULL}/block");
    assert_eq!(status(&server, PLAIN, &block).await, 204);
    let closed = |thread: Value, reviews: Value| {
        json!({
            "profile": 404, "library": 404, "followers": 404, "found": false, "feed": [],
            "thread": thread, "reviews": reviews,
        })
    };
    let by_them = sight(&server, PLAIN, FULL).await;
    assert_eq!(by_them, closed(json!([]), json!([])));
    let mut other_side = closed(json!([FULL]), json!([FULL]));
    other_side["profile"] = json!(404);
    assert_eq!(
        sight(&server, FULL, PLAIN).await,
        other_side,
        "their own stays"
    );
    assert_eq!(touches(&server, PLAIN, theirs).await, [404; 7]);
    let unblock = format!("DELETE /users/{FULL}/block");
    assert_eq!(status(&server, PLAIN, &unblock).await, 204);
    let after = sight(&server, PLAIN, FULL).await;
    assert_eq!(after["profile"], 200);
    assert_eq!(
        (&after["thread"], &after["feed"]),
        (&json!([FULL]), &json!([]))
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_blocked_one_cannot_reach_the_blockers_things_either() {
    let server = server().await;
    let theirs = acquainted(&server).await;
    let block = format!("POST /users/{PLAIN}/block");
    assert_eq!(status(&server, FULL, &block).await, 204);
    assert_eq!(touches(&server, PLAIN, theirs).await, [404; 7]);
    let seen = sight(&server, PLAIN, FULL).await;
    assert_eq!(
        (&seen["thread"], &seen["reviews"], &seen["profile"]),
        (&json!([]), &json!([]), &json!(404))
    );
    // Blocking back is allowed, and only the one who blocked can undo their own.
    let back = format!("POST /users/{FULL}/block");
    assert_eq!(status(&server, PLAIN, &back).await, 204);
    let undo = format!("DELETE /users/{FULL}/block");
    assert_eq!(status(&server, PLAIN, &undo).await, 204);
    assert_eq!(sight(&server, PLAIN, FULL).await["profile"], 404);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_suspended_account_is_left_out_of_everything() {
    let server = server().await;
    let theirs = acquainted(&server).await;
    let like = format!("POST /comments/{}/like", theirs.0);
    assert_eq!(status(&server, PLAIN, &like).await, 204);
    server
        .schema
        .run(&format!("UPDATE users SET banned = true WHERE id = {FULL}"))
        .await;
    let seen = sight(&server, PLAIN, FULL).await;
    let hidden = json!({
        "profile": 410, "library": 410, "followers": 410, "found": false, "feed": [],
        "thread": [], "reviews": [],
    });
    assert_eq!(seen, hidden);
    assert_eq!(touches(&server, PLAIN, theirs).await, [404; 7]);
    let (_, me) = ask(&server, PLAIN, (&format!("GET /users/{PLAIN}"), "")).await;
    assert_eq!((&me["followers"], &me["following"]), (&json!(0), &json!(0)));
    let (_, blocked) = ask(&server, PLAIN, ("GET /users/blocked", "")).await;
    assert_eq!(blocked, json!([]));
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_suspended_accounts_reactions_are_not_counted() {
    let server = server().await;
    let mine = comment(&server, PLAIN, None).await;
    let like = format!("POST /comments/{mine}/like");
    for user in [FULL, OTHER] {
        assert_eq!(status(&server, user, &like).await, 204);
    }
    let likes = async || {
        let thread = ask(&server, PLAIN, ("GET /comments?title_id=1", ""))
            .await
            .1;
        thread[0]["likes"].clone()
    };
    assert_eq!(likes().await, 2);
    let suspend = format!("UPDATE users SET banned = true WHERE id = {OTHER}");
    server.schema.run(&suspend).await;
    assert_eq!(likes().await, 1);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn others_see_a_library_without_its_notes_and_its_owner_with_them() {
    let server = server().await;
    let added = r#"{"media_type": "tv_show", "title_id": 2, "status": "watching",
        "notes": "private", "url": "https://example.org/a"}"#;
    assert_eq!(ask(&server, FULL, ("POST /media", added)).await.0, 201);
    let library = format!("GET /users/{FULL}/media");
    let (_, own) = ask(&server, FULL, (&library, "")).await;
    let (_, seen) = ask(&server, PLAIN, (&library, "")).await;
    assert_eq!(each(&own, "notes"), ["private"]);
    for owner_only in ["notes", "url", "last_watched_at"] {
        assert_eq!(each(&seen, owner_only), [Value::Null], "{owner_only}");
    }
    assert!(!own[0]["last_watched_at"].is_null());
    assert_eq!(each(&seen, "status"), ["watching"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_profile_counts_an_episode_by_its_own_runtime() {
    let server = server().await;
    server
        .schema
        .run(&format!(
            "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
                pages_read, created_at, updated_at)
            VALUES (50, {FULL}, 2, 'watching', 2, false, 0, now(), now()),
                (51, {FULL}, 1, 'completed', 0, false, 0, now(), now());
            INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
            VALUES (50, 1, 1, now()), (50, 1, 2, now());"
        ))
        .await;
    let (_, profile) = ask(&server, PLAIN, (&format!("GET /users/{FULL}"), "")).await;
    // Two episodes of 30 minutes, one of them 45 in truth, and a film of 100.
    assert_eq!(profile["total_watch_minutes"], 175);
    assert_eq!(profile["items"], 2);
    server.stop().await.remove().await;
}

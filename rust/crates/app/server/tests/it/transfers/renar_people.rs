/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.433029
+ Revised: 	2026/12/29 17:07:25.169390
*/

//! What an import of Renar's own makes of lists, reviews, comments, people and the profile.

use serde_json::{Value, json};

use super::{FULL, PLAIN, ask, ended, import, renar, send, server};

fn film(name: &str, fields: &Value) -> Value {
    let mut film = json!({"source": "films", "ref": null, "title": name});
    let fields = fields.as_object().expect("fields").clone();
    film.as_object_mut().expect("a film").extend(fields);
    film
}

fn films(names: &[&str]) -> Value {
    names.iter().map(|name| film(name, &json!({}))).collect()
}

const LISTS: &str = "SELECT name || ': ' || coalesce(string_agg(title, ', ' ORDER BY position), '')
    FROM lists LEFT JOIN list_items ON list_id = lists.id
    LEFT JOIN titles ON titles.id = list_items.title_id GROUP BY lists.id ORDER BY lists.id";

#[tokio::test]
async fn a_list_gains_what_it_lacks_after_what_it_has() {
    let server = server("").await;
    let lists = |lists: Value| renar(&json!({"lists": lists}));
    let file = lists(json!([{"name": "Best", "items": films(&["Heat", "Ran"])}]));
    assert_eq!(
        import(&server, PLAIN, &file).await,
        json!({"lists": 1, "list_items": 2})
    );
    let file = lists(json!([{"name": "Best", "items": films(&["Up", "Ran", "Up"])}]));
    assert_eq!(
        import(&server, PLAIN, &file).await,
        json!({"list_items": 1})
    );
    let odd = json!([{"name": " ", "items": films(&["Heat"])}, 7, {"name": "Odd", "items": [
        film("", &json!({})), {"source": "songs", "title": "x"}, film("Up", &json!({}))]}]);
    let done = import(&server, PLAIN, &lists(odd)).await;
    let left_out =
        json!({"lists": 1, "list_items": 1, "lists_skipped": 2, "list_items_skipped": 2});
    assert_eq!(done, left_out);
    let schema = server.stop().await;
    assert_eq!(
        schema.lines(LISTS).await,
        ["Best: Heat, Ran, Up", "Odd: Up"]
    );
    schema.remove().await;
}

#[tokio::test]
async fn two_lists_of_one_name_go_back_into_themselves_and_none_is_overfilled() {
    let server = server("").await;
    let of = |month: u8, name: &str| {
        let made = format!("2020-{month:02}-01T00:00:00+00:00");
        json!({"name": "Best", "items": films(&[name]), "created_at": made})
    };
    let file = json!({"lists": [of(8, "Heat"), of(9, "Ran")]});
    import(&server, PLAIN, &renar(&file)).await;
    let file = json!({"lists": [of(9, "Ran"), of(8, "Heat")]});
    assert_eq!(import(&server, PLAIN, &renar(&file)).await, json!({}));
    let names: Vec<String> = (0..2001).map(|number| format!("Film {number}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let file = json!({"lists": [{"name": "Long", "items": films(&names),
        "created_at": "2999-01-01T00:00:00Z"}]});
    let done = import(&server, PLAIN, &renar(&file)).await;
    assert_eq!(
        done,
        json!({"lists": 1, "list_items": 2000, "list_items_skipped": 1})
    );
    let schema = server.stop().await;
    let lists = schema.lines(LISTS).await;
    assert_eq!(lists[..2], ["Best: Heat", "Best: Ran"]);
    let made = "SELECT (created_at AT TIME ZONE 'UTC')::date::text FROM lists ORDER BY id LIMIT 2";
    assert_eq!(schema.lines(made).await, ["2020-08-01", "2020-09-01"]);
    let is_past = "SELECT bool_and(created_at <= now())::text FROM lists";
    assert_eq!(schema.lines(is_past).await, ["true"]);
    schema.remove().await;
}

#[tokio::test]
async fn only_who_may_write_reviews_gets_them_back() {
    let server = server("").await;
    let long = "y".repeat(10_001);
    let file = renar(&json!({"reviews": [
        film("Heat", &json!({"text": "Grand", "rating": 91, "created_at": "2020-01-01T00:00:00Z"})),
        film("Heat", &json!({"text": "Again", "rating": 10})),
        film("Ran", &json!({"text": long, "rating": 50})),
        film("Up", &json!({"text": " ", "rating": 50})), film("Up", &json!({"text": "No grade"})), 7,
    ]}));
    assert_eq!(
        import(&server, PLAIN, &file).await,
        json!({"reviews_skipped": 6})
    );
    let done = import(&server, FULL, &file).await;
    assert_eq!(done, json!({"reviews": 2, "reviews_skipped": 3}));
    let schema = server.stop().await;
    let reviews = "SELECT concat_ws(' ', user_id, title, length(text), reviews.rating,
        reviews.created_at < '2021-01-01') FROM reviews JOIN titles ON titles.id = title_id
        ORDER BY reviews.id";
    assert_eq!(
        schema.lines(reviews).await,
        ["2 Heat 5 91 t", "2 Ran 10000 50 f"]
    );
    schema.remove().await;
}

/// Comments that can be used, some that can't, and a thread too deep to be shown.
fn comments() -> Vec<Value> {
    let on = |fields: &Value| film("Heat", fields);
    let mut comments = vec![
        json!({"id": "b", "parent_id": "a", "text": "second"}),
        on(
            &json!({"id": "a", "parent_id": null, "text": "first", "created_at": "2020-01-01T10:00:00"}),
        ),
        on(&json!({"id": [1], "text": "an id that is none"})),
        on(&json!({"id": true, "text": "nor is this"})),
        json!({"id": 3, "text": "nor its parent", "parent_id": {"x": 1}}),
        json!({"id": 4, "text": "to a stranger", "parent_id": 99}),
        on(&json!({"id": 5, "text": " "})),
        json!({"id": 6, "text": "beneath one left out", "parent_id": 5}),
        on(&json!({"id": 7, "text": "a film has no episodes", "season": 1, "episode": 1})),
        json!({"id": 8, "source": "series", "title": "Dark", "text": "half a place", "season": 1}),
        json!({"id": 9, "source": "series", "title": "Dark", "text": "a place", "season": 1,
            "episode": 2}),
        // The number 1 and the text "1" are two ids.
        on(&json!({"id": 1, "text": "a number"})),
        json!({"id": 10, "parent_id": "1", "text": "to a text"}),
    ];
    // A thread is shown eight deep.
    comments.push(on(&json!({"id": 100, "text": "depth 0"})));
    let deeper = (1..10).map(|depth| {
        json!({"id": 100 + depth, "parent_id": 99 + depth, "text": format!("depth {depth}")})
    });
    comments.extend(deeper);
    comments
}

#[tokio::test]
async fn comments_keep_their_threads_and_what_answers_nothing_is_left_out() {
    let server = server("").await;
    let file = renar(&json!({"comments": comments()}));
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"comments": 12, "comments_skipped": 11}));
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"comments_skipped": 11}));
    let schema = server.stop().await;
    let written = "SELECT concat_ws(' ', own.text, 'to', above.text, own.season, own.episode)
        FROM comments AS own LEFT JOIN comments AS above ON above.id = own.parent_id
        WHERE own.text NOT LIKE 'depth%' ORDER BY own.text";
    let kept = [
        "a number to",
        "a place to 1 2",
        "first to",
        "second to first",
    ];
    assert_eq!(schema.lines(written).await, kept);
    let dated = "SELECT text FROM comments WHERE created_at = '2020-01-01 10:00:00+00'";
    assert_eq!(schema.lines(dated).await, ["first"]);
    let deepest = "SELECT max(text) FROM comments WHERE text LIKE 'depth%'";
    assert_eq!(schema.lines(deepest).await, ["depth 7"]);
    schema.remove().await;
}

#[tokio::test]
async fn whom_someone_follows_and_blocks_comes_back_within_the_rules_of_both() {
    let blocked = "INSERT INTO user_blocks (blocker_id, blocked_id, created_at)
        VALUES (5, 1, now());";
    let server = server(blocked).await;
    let file = renar(&json!({"social": {
        "following": ["SEED_long", "seed_long", "seed_plain", "nobody_at_all", "seed_fresh",
            "seed_banned", "seed_late", 7, ""],
        "followers": ["seed_full"],
        "blocked_users": [{"username": "seed_late", "blocked_at": "2020-01-01T00:00:00Z"},
            {"username": "seed_plain"}, {"username": "nobody_at_all"}, 7],
    }}));
    let done = import(&server, PLAIN, &file).await;
    assert_eq!((&done["follows"], &done["blocks"]), (&json!(1), &json!(1)));
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(
        (&again["follows"], &again["blocks"]),
        (&Value::Null, &Value::Null)
    );
    let schema = server.stop().await;
    let follows = "SELECT follower_id || ' ' || followed_id FROM follows";
    assert_eq!(schema.lines(follows).await, ["1 3"]);
    let blocks = "SELECT blocked_id || ' ' || (created_at AT TIME ZONE 'UTC')::date
        FROM user_blocks WHERE blocker_id = 1";
    assert_eq!(schema.lines(blocks).await, ["6 2020-01-01"]);
    schema.remove().await;
}

/// The settings of a profile come back as far as the account may have them, and nothing that
/// says who it is or what it paid for.
#[tokio::test]
async fn a_profile_gives_its_settings_and_no_rank() {
    let server = server("").await;
    let file = renar(&json!({"profile": {
        "username": "someone_else", "email": "someone@example.com", "is_premium": true,
        "premium_until": "2999-01-01T00:00:00Z", "verified": true, "total_watch_minutes": 9999,
        "language": "gl", "theme": "no theme", "show_original_titles": true,
        "home_hero_enabled": "false", "ring_color": "#112233", "home_on_launch": false,
        "shows_leaks": true,
    }, "badges": {"badges": [{"badge": "films", "tier": 3, "earned_at": "2020-01-01T00:00:00Z"}],
        "daily_streak": {"last_day": "2020-01-01", "run_days": 99, "longest": 99}}}));
    import(&server, PLAIN, &file).await;
    import(&server, FULL, &file).await;
    let (_, me) = ask(&server, PLAIN, ("GET /auth/me", "")).await;
    assert_eq!(
        (&me["username"], &me["email"]),
        (&json!("seed_plain"), &json!("seed_plain@example.com"))
    );
    assert_eq!(
        (&me["is_premium"], &me["verified"]),
        (&json!(false), &json!(false))
    );
    let schema = server.stop().await;
    let settings = "SELECT concat_ws('|', language, show_original_titles, home_hero_enabled,
        coalesce(ring_color, '-'), shows_leaks) FROM users WHERE id < 3 ORDER BY id";
    assert_eq!(
        schema.lines(settings).await,
        ["gl|t|f|-|t", "gl|t|f|#112233|t"]
    );
    let earned = "SELECT (SELECT count(*) FROM user_badges WHERE user_id = 1) || ' '
        || (SELECT count(*) FROM user_streaks WHERE user_id = 1)";
    assert_eq!(schema.lines(earned).await, ["0 0"]);
    schema.remove().await;
}

/// The deletion of an account that has entries, while more of them come. It holds the account first, as the real one does.
const GONE: &str = "BEGIN; SELECT FROM users WHERE id = 8 FOR UPDATE;
    DELETE FROM status_changes WHERE media_item_id IN
        (SELECT id FROM media_items WHERE user_id = 8);
    DELETE FROM media_items WHERE user_id = 8; DELETE FROM import_jobs WHERE user_id = 8;
    DELETE FROM users WHERE id = 8; COMMIT;";

/// An account that is deleted meanwhile gets nothing more, and its import says so.
#[tokio::test]
async fn an_account_deleted_during_its_import_ends_it() {
    let server = server("").await;
    let names: Vec<String> = (0..300).map(|number| format!("Film {number}")).collect();
    let rows = names
        .iter()
        .map(|name| film(name, &json!({"status": "watching"})));
    let rows: Vec<Value> = rows.collect();
    let (status, told) = send(&server, 8, &renar(&json!({"library": rows}))).await;
    assert_eq!(status, 202, "{told}");
    server.schema.run(GONE).await;
    // Its session is gone too, so nobody can ask. The next import shows the server goes on.
    import(&server, PLAIN, &renar(&json!({}))).await;
    ended(&server, PLAIN).await;
    let schema = server.stop().await;
    let left = "SELECT count(*)::text FROM media_items WHERE user_id = 8";
    assert_eq!(schema.lines(left).await, ["0"]);
    schema.remove().await;
}

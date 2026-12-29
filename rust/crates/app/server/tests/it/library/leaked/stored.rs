/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 23:17:51.964858
+ Revised: 	2026/12/29 23:41:40.288046
*/

//! What others go on seeing of an entry with an early watch is what they saw before it, whatever happens
//! to the entry or the episode since. Of one without any it is what is stored.

use super::*;

const WATCHING: (&str, &str) = ("PATCH /media/{}", r#"{"status": "watching"}"#);
const PAUSED: &str = "UPDATE media_items SET status = 'paused' WHERE id = 2;";

/// The second account's entry as the first one sees it: whole in the library, and its row of the feed.
async fn told(server: &Running) -> [Value; 2] {
    let (_, library) = ask(server, PLAIN, ("GET /users/2/media", "")).await;
    let (_, feed) = ask(server, PLAIN, ("GET /feed", "")).await;
    let feed = feed.as_array().expect("a list");
    let row = feed.iter().find(|one| one["user_id"] == SHOWS);
    [library[0].clone(), row.expect("a row").clone()]
}

async fn done(server: &Running, sent: (&str, &str)) {
    let (status, why) = marks(server, SHOWS, sent).await;
    assert_eq!(status, 200, "{sent:?}: {why}");
}

/// The app's "next episode" marks it and then says by itself that a paused series is being watched.
#[tokio::test]
async fn going_on_with_a_paused_series_is_told_on_the_air_date() {
    let server = Running::beside(nobody(), &format!("{SERIES}{PAUSED}")).await;
    let before = told(&server).await;
    done(&server, (ONE, "{}")).await;
    done(&server, WATCHING).await;
    assert_eq!(mine(&server, SHOWS).await["status"], "watching");
    assert_eq!(told(&server).await, before);
    // What they leave or put off is told at once, and going on with it again isn't.
    for left in ["dropped", "want_to_watch", "paused"] {
        let body = format!(r#"{{"status": "{left}"}}"#);
        done(&server, ("PATCH /media/{}", &body)).await;
        let [entry, row] = told(&server).await;
        assert_eq!([&entry["status"], &row["status"]], [left, left]);
        done(&server, WATCHING).await;
        assert_eq!(told(&server).await, [entry, row]);
    }
    server.schema.run(AIRS).await;
    let [entry, row] = told(&server).await;
    assert_eq!([&entry["status"], &row["status"]], ["watching", "watching"]);
    server.stop().await.remove().await;
}

/// Finishing it all at once takes the early episode in: that is told on the air date too.
#[tokio::test]
async fn finishing_with_an_early_episode_is_told_on_the_air_date() {
    let ended = "UPDATE titles SET show_status = 'Ended';
        DELETE FROM episodes WHERE episode_number = 4; DELETE FROM episode_leaks WHERE episode_number = 4;";
    let server = Running::beside(nobody(), &format!("{SERIES}{PAUSED}{ended}")).await;
    let before = told(&server).await;
    done(&server, ("PATCH /media/{}", r#"{"status": "completed"}"#)).await;
    let own = mine(&server, SHOWS).await;
    assert_eq!(own["status"], "completed");
    assert_eq!(own["episodes_watched"], 3);
    assert_eq!(told(&server).await, before);
    server.schema.run(AIRS).await;
    assert_eq!(told(&server).await[0]["status"], "completed");
    server.stop().await.remove().await;
}

/// The date for others stays too, until they are to hear of something.
#[tokio::test]
async fn only_what_others_may_know_dates_an_entry_for_them() {
    let server = server().await;
    let before = told(&server).await;
    done(&server, (ONE, "{}")).await;
    let again = r#"{"season": 1, "episode": 3}"#;
    done(&server, ("POST /media/{}/rewatch", again)).await;
    assert_eq!(told(&server).await, before, "seen twice");
    let grade = ("PATCH /media/{}", r#"{"rating": 80}"#);
    done(&server, grade).await;
    let after = told(&server).await;
    for (now, then) in after.iter().zip(&before) {
        assert_eq!(now["rating"], 80);
        assert_eq!(now["episodes_watched"], then["episodes_watched"]);
    }
    assert_ne!(after[0]["updated_at"], before[0]["updated_at"]);
    let own = mine(&server, SHOWS).await;
    assert_eq!(after[0]["updated_at"], own["updated_at"]);
    // Whatever is done with the early one afterwards doesn't.
    done(&server, ("DELETE /media/{}/rewatch", again)).await;
    done(&server, WATCHING).await;
    assert_eq!(told(&server).await, after);
    let first = r#"{"season": 1, "episode": 1}"#;
    done(&server, ("POST /media/{}/rewatch", first)).await;
    let last = told(&server).await;
    assert_ne!(last[0]["updated_at"], after[0]["updated_at"], "an old one");
    server.stop().await.remove().await;
}

/// What is kept of an entry, as an answer tells it.
fn kept(told: &Value) -> Value {
    json!([told["status"], told["episodes_watched"], told["updated_at"]])
}

/// A catalogue puts an episode off, forgets its day or drops it: what was kept goes on counting.
#[tokio::test]
async fn an_episode_that_is_put_off_stays_hidden() {
    let server = Running::beside(nobody(), &format!("{SERIES}{PAUSED}")).await;
    let before = told(&server).await;
    done(&server, (ONE, "{}")).await;
    done(&server, WATCHING).await;
    for change in [
        "UPDATE episodes SET air_date = air_date + 40 WHERE episode_number = 3",
        "UPDATE episodes SET air_date = NULL WHERE episode_number = 3",
        "DELETE FROM episodes WHERE episode_number = 3",
    ] {
        server.schema.run(change).await;
        assert_eq!(
            told(&server).await.each_ref().map(kept),
            before.each_ref().map(kept),
            "{change}"
        );
    }
    server.stop().await.remove().await;
}

/// What was kept for one early watch says nothing of a later one.
#[tokio::test]
async fn what_was_kept_for_an_episode_that_aired_is_over() {
    let ended = "UPDATE titles SET show_status = 'Ended';";
    let server = Running::beside(nobody(), &format!("{SERIES}{PAUSED}{ended}")).await;
    done(&server, (ONE, "{}")).await;
    assert_eq!(told(&server).await[0]["status"], "paused");
    server.schema.run(AIRS).await;
    assert_eq!(told(&server).await[0]["status"], "completed");
    let next = "UPDATE episode_leaks SET opened_at = now() WHERE episode_number = 4";
    server.schema.run(next).await;
    let before = told(&server).await;
    done(&server, ("PUT /media/{}/episodes/1/4", "{}")).await;
    assert_eq!(told(&server).await, before);
    server.stop().await.remove().await;
}

/// Entries of every sort, of the second account, none with an early watch: films, books, and series that were
/// left, put off, finished though they go on, counted by hand, begun with specials, or have seasons
/// without a day. The first of them has an open leak, and the older seasons of `Late` aren't known.
const VARIED: &str = "INSERT INTO titles (id, media_type, title, show_status, total_episodes, page_count, created_at,
        updated_at) VALUES (21, 'film', 'Film', NULL, NULL, NULL, now(), now()),
        (22, 'film', 'Another', NULL, NULL, NULL, now(), now()), (23, 'book', 'Book', NULL, NULL, 300, now(), now()),
        (24, 'tv_show', 'Paused', 'Returning Series', 4, NULL, now(), now()),
        (25, 'tv_show', 'Dropped', 'Returning Series', 4, NULL, now(), now()),
        (26, 'tv_show', 'Finished', 'Returning Series', 4, NULL, now(), now()),
        (27, 'tv_show', 'Counted', 'Returning Series', 4, NULL, now(), now()),
        (28, 'tv_show', 'Late', 'Returning Series', 30, NULL, now(), now()),
        (29, 'tv_show', 'Specials', 'Ended', 4, NULL, now(), now()),
        (30, 'tv_show', 'Undated', 'Returning Series', 8, NULL, now(), now()),
        (31, 'tv_show', 'Seen all', 'Ended', 2, NULL, now(), now()),
        (32, 'tv_show', 'Unlisted', 'Returning Series', NULL, NULL, now(), now()),
        (33, 'tv_show', 'Planned', 'Returning Series', 4, NULL, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT t, CASE t WHEN 28 THEN 3 ELSE 1 END, e,
            CASE WHEN e < 3 THEN '2020-01-01' ELSE (now() AT TIME ZONE 'UTC')::date + 5 * e END, now()
        FROM unnest(ARRAY[24, 25, 26, 27, 28, 29, 30, 31, 33]) AS t, generate_series(1, 4) AS e;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT 29, 0, e, '2020-01-01', now() FROM generate_series(1, 2) AS e
        UNION ALL SELECT 30, 2, e, NULL::date, now() FROM generate_series(1, 4) AS e;
    INSERT INTO media_items (id, user_id, title_id, status, current_season, current_episode, episodes_watched,
        pages_read, rating, is_favorite, created_at, updated_at)
    SELECT id, 2, id, status::watchstatus, season, episode, watched, pages, rating, id % 2 = 0,
        now() - interval '40 days', now() - (id % 7) * interval '3 days' - interval '2 days'
    FROM (VALUES (21, 'completed', NULL, NULL, 0, 0, 90), (22, 'want_to_watch', NULL, NULL, 0, 0, NULL),
        (23, 'watching', NULL, NULL, 0, 120, NULL), (24, 'paused', 1, 2, 2, 0, 70),
        (25, 'dropped', 1, 1, 1, 0, NULL), (26, 'completed', 1, 2, 2, 0, 80),
        (27, 'watching', 1, 2, 2, 0, NULL), (28, 'watching', 3, 1, 21, 0, NULL),
        (29, 'watching', 1, 2, 4, 0, NULL), (30, 'watching', 2, 1, 5, 0, NULL),
        (31, 'watching', 1, 2, 2, 0, 60), (32, 'completed', 2, 9, 19, 0, NULL),
        (33, 'want_to_watch', NULL, NULL, 0, 0, NULL))
        AS given (id, status, season, episode, watched, pages, rating);
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        SELECT i, 1, e, now() - interval '30 days' FROM unnest(ARRAY[24, 26, 31]) AS i, generate_series(1, 2) AS e
        UNION ALL SELECT 25, 1, 1, now() - interval '30 days'
        UNION ALL SELECT 29, s, e, now() - interval '30 days' FROM generate_series(0, 1) AS s, generate_series(1, 2) AS e;
    INSERT INTO comments (user_id, title_id, text, created_at) SELECT 2, id, 'So long', now() FROM titles;";

/// An entry of the database, by the names of an answer.
const STORED: &str = "SELECT json_build_object('id', id, 'status', status, 'rating', rating,
        'episodes_watched', episodes_watched, 'current_season', current_season,
        'current_episode', current_episode, 'is_favorite', is_favorite, 'pages_read', pages_read)::text
    FROM media_items WHERE user_id = 2 ORDER BY updated_at DESC, id DESC";

/// Whether every field that both have is the same.
fn assert_agree(told: &Value, stored: &Value) {
    for (field, value) in told.as_object().expect("an entry") {
        if let Some(kept) = stored.get(field) {
            assert_eq!(value, kept, "{field} of {stored}");
        }
    }
}

#[tokio::test]
async fn without_an_early_watch_others_see_what_is_stored() {
    let server = Running::beside(nobody(), &format!("{SERIES}{VARIED}")).await;
    let stored = server.schema.lines(STORED).await;
    let stored: Vec<Value> = stored
        .iter()
        .map(|line| serde_json::from_str(line).expect("an entry"))
        .collect();
    assert_eq!(stored.len(), 14);
    let (_, own) = ask(&server, SHOWS, ("GET /media?limit=50", "")).await;
    let own = own.as_array().expect("a list");
    let (_, library) = ask(&server, PLAIN, ("GET /users/2/media?limit=50", "")).await;
    let library = library.as_array().expect("a list");
    assert_eq!(library.len(), stored.len());
    for (told, kept) in library.iter().zip(&stored) {
        assert_agree(told, kept);
        let mine = own.iter().find(|one| one["id"] == kept["id"]);
        let mine = mine.expect("the owner has it");
        assert_eq!(told["updated_at"], mine["updated_at"], "{kept}");
    }
    let (_, feed) = ask(&server, PLAIN, ("GET /feed?limit=50", "")).await;
    let feed = feed.as_array().expect("a list").iter();
    let feed: Vec<&Value> = feed.filter(|row| row["user_id"] == SHOWS).collect();
    assert_eq!(feed.len(), stored.len());
    for (row, kept) in feed.iter().zip(&stored) {
        assert_eq!(row["item_id"], kept["id"]);
        assert_agree(row, kept);
        let call = format!("GET /comments?title_id={}", row["title_id"]);
        let (_, thread) = ask(&server, PLAIN, (&call, "")).await;
        let begun = ["watching", "completed"].contains(&kept["status"].as_str().expect("a name"));
        assert_eq!(thread[0]["seen_by_author"], begun, "{kept}");
        assert_eq!(thread[0]["author_rating"], kept["rating"], "{kept}");
    }
    server.stop().await.remove().await;
}

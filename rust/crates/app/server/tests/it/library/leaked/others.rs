/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 18:05:40.454654
+ Revised: 	2026/12/29 23:41:39.950618
*/

//! What somebody else hears of an early watch and of a leak: nothing before the episode airs.

use super::*;

/// The second and the third account wrote about the episode that leaked, and about the series.
const COMMENTS: &str = "INSERT INTO comments (user_id, title_id, season, episode, text, created_at)
    SELECT n, 1, 1, 3, 'So quiet', now() FROM generate_series(2, 3) AS n
    UNION ALL SELECT n, 1, NULL, NULL, 'So long', now() FROM generate_series(2, 3) AS n;";
const OF_EPISODE: &str = "GET /comments?title_id=1&season=1&episode=3";
const OF_SERIES: &str = "GET /comments?title_id=1";

/// What a thread says of the second account's watch, to a reader.
async fn told(server: &Running, reader: i32, thread: &str) -> Value {
    let (status, thread) = ask(server, reader, (thread, "")).await;
    assert_eq!(status, 200, "{thread}");
    let list = thread.as_array().expect("a list");
    let theirs = list.iter().find(|one| one["user_id"] == SHOWS);
    let theirs = theirs.expect("their comment");
    json!([theirs["seen_by_author"], theirs["author_rating"]])
}

#[tokio::test]
async fn a_comment_tells_of_an_early_watch_once_it_airs() {
    let first = format!("{SERIES}{COMMENTS}");
    let server = Running::beside(nobody(), &first).await;
    let nothing = json!([false, null]);
    assert_eq!(told(&server, PLAIN, OF_EPISODE).await, nothing);
    let graded = (ONE, r#"{"rating": 90}"#);
    assert_eq!(marks(&server, SHOWS, graded).await.0, 200);
    assert_eq!(told(&server, PLAIN, OF_EPISODE).await, nothing);
    assert_eq!(told(&server, SHOWS, OF_EPISODE).await, json!([true, 90]));
    server.schema.run(CLOSE).await;
    assert_eq!(told(&server, PLAIN, OF_EPISODE).await, nothing, "closed");
    server.schema.run(AIRS).await;
    assert_eq!(told(&server, PLAIN, OF_EPISODE).await, json!([true, 90]));
    server.stop().await.remove().await;
}

/// Whoever watched nothing but what leaked has watched nothing of the series yet.
#[tokio::test]
async fn a_series_begun_early_is_not_begun_for_others() {
    let nothing = "DELETE FROM episode_watches WHERE media_item_id = 2;
        UPDATE media_items SET status = 'want_to_watch', episodes_watched = 0, current_season = NULL,
            current_episode = NULL WHERE id = 2;";
    let first = format!("{SERIES}{COMMENTS}{nothing}");
    let server = Running::beside(nobody(), &first).await;
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    assert_eq!(mine(&server, SHOWS).await["status"], "watching");
    assert_eq!(seen(&server).await.0["status"], "want_to_watch");
    assert_eq!(told(&server, PLAIN, OF_SERIES).await[0], false);
    assert_eq!(told(&server, SHOWS, OF_SERIES).await[0], true);
    server.schema.run(AIRS).await;
    assert_eq!(told(&server, PLAIN, OF_SERIES).await[0], true);
    server.stop().await.remove().await;
}

/// The status of the second account's entry in their library and in the feed, as the first one sees it.
async fn statuses(server: &Running) -> [Value; 2] {
    let (library, _) = seen(server).await;
    let (_, feed) = ask(server, PLAIN, ("GET /feed", "")).await;
    let feed = feed.as_array().expect("a list").iter();
    let theirs = feed.filter(|one| one["user_id"] == SHOWS);
    let theirs = theirs.map(|one| one["status"].clone()).next();
    [library["status"].clone(), theirs.unwrap_or_default()]
}

/// An ended series that somebody finished has an episode more for them, and for nobody else.
#[tokio::test]
async fn a_finished_series_stays_so_for_others_when_an_episode_leaks() {
    let ended =
        "UPDATE titles SET show_status = 'Ended'; UPDATE media_items SET status = 'completed';";
    let server = Running::beside(nobody(), &format!("{SERIES}{ended}")).await;
    assert_eq!(statuses(&server).await, ["completed", "completed"]);
    // What follows for its owner once a leak is opened (`Database::settle_step`).
    let opened = "UPDATE media_items SET status = 'watching' WHERE id = 2";
    server.schema.run(opened).await;
    assert_eq!(mine(&server, SHOWS).await["status"], "watching");
    assert_eq!(statuses(&server).await, ["completed", "completed"]);
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    assert_eq!(mine(&server, SHOWS).await["status"], "completed");
    assert_eq!(seen(&server).await.0["status"], "completed");
    let gone = r#"{"watched": false}"#;
    assert_eq!(marks(&server, SHOWS, (ONE, gone)).await.0, 200);
    assert_eq!(statuses(&server).await, ["completed", "completed"]);
    // Once it airs there is one to see for everybody.
    server.schema.run(AIRS).await;
    assert_eq!(statuses(&server).await, ["watching", "watching"]);
    server.stop().await.remove().await;
}

/// What can become of a leak, or of the row of its episode, one after the other.
const FATES: [(&str, &str); 5] = [
    ("closed", CLOSE),
    (
        "without its row",
        "DELETE FROM episodes WHERE episode_number = 3",
    ),
    (
        "listed again",
        "INSERT INTO episodes (title_id, season, episode_number, name, air_date, updated_at)
            VALUES (1, 1, 3, 'Reeds', (now() AT TIME ZONE 'UTC')::date + 5, now())",
    ),
    (
        "waiting",
        "UPDATE episode_leaks SET refused_at = NULL, opened_at = NULL",
    ),
    ("unknown", "DELETE FROM episode_leaks"),
];
/// The fields of an entry that an early watch moves.
const MOVED: [&str; 7] = [
    "status",
    "episodes_aired",
    "episodes_left",
    "episodes_watched",
    "current_season",
    "current_episode",
    "updated_at",
];

/// What nobody else hears, whatever became of the leak or of the episode's row.
#[tokio::test]
async fn an_early_watch_is_hidden_whatever_became_of_its_leak() {
    let first = format!("{SERIES}{COMMENTS}");
    let server = Running::beside(nobody(), &first).await;
    let before = seen(&server).await;
    let graded = (ONE, r#"{"rating": 90}"#);
    assert_eq!(marks(&server, SHOWS, graded).await.0, 200);
    let averages = ("GET /media/episode-ratings/show?title_id=1", "");
    let nothing = json!([false, null]);
    for (what, change) in FATES {
        server.schema.run(change).await;
        let (entry, feed) = seen(&server).await;
        for field in MOVED {
            assert_eq!(entry[field], before.0[field], "{what}: {field}");
        }
        assert_eq!(feed, before.1, "{what}");
        let comment = told(&server, PLAIN, OF_EPISODE).await;
        assert_eq!(comment, nothing, "{what}");
        let (_, average) = ask(&server, PLAIN, averages).await;
        assert!(!average.to_string().contains("90"), "{what}: {average}");
    }
    server.schema.run(AIRS).await;
    assert_eq!(told(&server, PLAIN, OF_EPISODE).await, json!([true, 90]));
    server.stop().await.remove().await;
}

/// Others see the status from before an early watch, also when that gave the entry another one.
#[tokio::test]
async fn an_early_watch_changes_no_status_for_others() {
    let ended = "UPDATE titles SET show_status = 'Ended';
        DELETE FROM episodes WHERE episode_number = 4; DELETE FROM episode_leaks WHERE episode_number = 4;";
    let begun = "DELETE FROM episode_watches WHERE media_item_id = 2; UPDATE media_items
        SET episodes_watched = 0, current_season = NULL, current_episode = NULL WHERE id = 2;";
    let paused = "UPDATE media_items SET status = 'paused' WHERE id = 2;";
    let half = "DELETE FROM episode_watches WHERE media_item_id = 2 AND episode = 2;
        UPDATE media_items SET episodes_watched = 1, current_episode = 1 WHERE id = 2;";
    let wanted = "UPDATE media_items SET status = 'want_to_watch' WHERE id = 2;";
    for (rows, own, shown) in [
        (begun.to_owned(), "watching", "watching"),
        (format!("{ended}{paused}"), "completed", "paused"),
        (format!("{half}{wanted}"), "watching", "want_to_watch"),
    ] {
        let server = Running::beside(nobody(), &format!("{SERIES}{rows}")).await;
        assert_eq!(statuses(&server).await, [shown, shown]);
        assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
        assert_eq!(mine(&server, SHOWS).await["status"], own);
        assert_eq!(statuses(&server).await, [shown, shown]);
        // What they choose themselves is told as ever.
        let dropped = ("PATCH /media/{}", r#"{"status": "dropped"}"#);
        assert_eq!(marks(&server, SHOWS, dropped).await.0, 200);
        assert_eq!(statuses(&server).await, ["dropped", "dropped"]);
        server.stop().await.remove().await;
    }
}

/// An episode that aired is watched as ever, also after an early one.
#[tokio::test]
async fn an_ordinary_watch_after_an_early_one_is_told() {
    let begun = "DELETE FROM episode_watches WHERE media_item_id = 2; UPDATE media_items
        SET status = 'want_to_watch', episodes_watched = 0, current_season = NULL,
            current_episode = NULL WHERE id = 2;";
    let server = Running::beside(nobody(), &format!("{SERIES}{begun}")).await;
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    assert_eq!(statuses(&server).await, ["want_to_watch", "want_to_watch"]);
    let first = "PUT /media/{}/episodes/1/1";
    assert_eq!(marks(&server, SHOWS, (first, "{}")).await.0, 200);
    assert_eq!(statuses(&server).await, ["watching", "watching"]);
    assert_eq!(seen(&server).await.0["episodes_watched"], 1);
    server.stop().await.remove().await;
}

/// What the second account's entry says of how far they are, in their library and in the feed.
async fn far(server: &Running) -> (Value, Value) {
    let (entry, _) = seen(server).await;
    let (_, feed) = ask(server, PLAIN, ("GET /feed", "")).await;
    let feed = feed.as_array().expect("a list").iter();
    let theirs = feed.filter(|one| one["user_id"] == SHOWS);
    let counts = theirs.map(|one| one["episodes_watched"].clone()).collect();
    let place = ["current_season", "current_episode", "episodes_watched"];
    (json!(place.map(|field| entry[field].clone())), counts)
}

/// Progress can be typed in, of any number. What it says of an episode that hasn't aired is told to nobody else.
#[tokio::test]
async fn typed_progress_is_told_as_far_as_the_series_aired() {
    let begun = "DELETE FROM episode_watches WHERE media_item_id = 2; UPDATE media_items
        SET episodes_watched = 0, current_season = NULL, current_episode = NULL WHERE id = 2;";
    let server = Running::beside(nobody(), &format!("{SERIES}{begun}")).await;
    let typed = r#"{"current_season": 1, "current_episode": 4, "episodes_watched": 4}"#;
    let (status, told) = marks(&server, SHOWS, ("PATCH /media/{}", typed)).await;
    assert_eq!(status, 200, "{told}");
    assert_eq!(told["episodes_watched"], 4);
    assert_eq!(mine(&server, SHOWS).await["current_episode"], 4);
    assert_eq!(far(&server).await, (json!([1, 2, 2]), json!([2])));
    // Where no day is known nobody can say that it hasn't aired.
    let unknown = "DELETE FROM episode_leaks; UPDATE episodes SET air_date = NULL";
    server.schema.run(unknown).await;
    assert_eq!(far(&server).await, (json!([1, 4, 4]), json!([4])));
    server.schema.run("DELETE FROM episodes").await;
    assert_eq!(far(&server).await, (json!([1, 4, 4]), json!([4])));
    server.stop().await.remove().await;
}

/// The pages of a library and of the feed stay whole and in order when early watches move entries down.
#[tokio::test]
async fn the_pages_of_others_go_on_as_before_an_early_watch() {
    let many = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        SELECT n, 'film', 'F' || n, now(), now() FROM generate_series(21, 26) AS n;
        INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
        SELECT n, 2, n, 'completed', 0, false, now() - interval '9 days', now() - (n - 20) * interval '15 hours'
        FROM generate_series(21, 26) AS n;";
    let server = Running::beside(nobody(), &format!("{SERIES}{many}")).await;
    let pages = async |call: &str, field: &str| {
        let mut all = Vec::new();
        for offset in 0..9 {
            let call = format!("{call}?limit=1&offset={offset}");
            let (_, page) = ask(&server, PLAIN, (&call, "")).await;
            let page = page.as_array().expect("a list").iter();
            all.extend(page.map(|one| one[field].clone()));
        }
        all
    };
    let (library, feed) = (("GET /users/2/media", "id"), ("GET /feed", "item_id"));
    let before = [
        pages(library.0, library.1).await,
        pages(feed.0, feed.1).await,
    ];
    assert_eq!((before[0].len(), before[1].len()), (7, 8));
    assert_eq!(marks(&server, SHOWS, (ONE, "{}")).await.0, 200);
    let after = [
        pages(library.0, library.1).await,
        pages(feed.0, feed.1).await,
    ];
    assert_eq!(after, before);
    server.stop().await.remove().await;
}

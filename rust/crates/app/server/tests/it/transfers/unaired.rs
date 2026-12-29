/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 19:14:35.202632
+ Revised: 	2026/12/30 00:27:32.011579
*/

//! A file may say that an episode was watched before it aired: an early screening, or a leak. That comes back
//! as everything else does, earns nothing, and is nobody else's to know until the air date.

use renar_fake_service::FakeService;
use serde_json::{Value, json};

use super::tv_time::{answer, beside, episodes, series, tv_time};
use super::{FULL, PLAIN, ask, import, renar, server};
use crate::running::Running;

/// A series of which nothing aired yet, with another account that follows the one who imports.
const SOON: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, title_key, show_status, created_at,
        updated_at) VALUES (1, 'tv_show', 555, 'Dark', 'dark', 'Returning Series', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        SELECT 1, 1, n, (now() AT TIME ZONE 'UTC')::date + 7 * n, now() FROM generate_series(1, 3) AS n;
    INSERT INTO follows (follower_id, followed_id, created_at) VALUES (2, 1, now());";
/// It began: the first episode is out.
const BEGAN: &str = "UPDATE episodes SET air_date = '2020-01-01' WHERE episode_number = 1;";

/// A file with both of the first episodes, the second one graded, and a comment on that.
fn file() -> Vec<u8> {
    let watches = json!([
        {"season": 1, "episode": 1, "watched_at": "2020-01-03T20:00:00Z", "date_origin": "marked"},
        {"season": 1, "episode": 2, "watched_at": "2020-01-04T20:00:00Z", "date_origin": "marked",
            "rating": 90}]);
    let mut events = watches.clone();
    for event in events.as_array_mut().expect("a list") {
        event["is_first_watch"] = json!(true);
    }
    renar(
        &json!({"library": [{"source": "series", "ref": "555", "title": "Dark", "year": 2017,
        "status": "watching", "episode_watches": watches, "watch_events": events}]}),
    )
}

/// What the other account sees: the entry in the library and in the feed, the comment's writer, the
/// community's grades and the shelf.
async fn seen(server: &Running) -> Value {
    let get = async |call: &str| {
        let (status, told) = ask(server, FULL, (call, "")).await;
        assert_eq!(status, 200, "{call}: {told}");
        told
    };
    let entry = get("GET /users/1/media").await[0].clone();
    let fed = get("GET /feed").await[0].clone();
    let comment = get("GET /comments?title_id=1&season=1&episode=2").await[0].clone();
    let grades = get("GET /media/episode-ratings/show?title_id=1").await;
    let badges = get("GET /users/1/badges").await["badges"].clone();
    json!([
        [
            entry["status"],
            entry["episodes_watched"],
            entry["current_episode"]
        ],
        [fed["status"], fed["episodes_watched"]],
        [comment["seen_by_author"], comment["author_rating"]],
        grades.to_string().contains("90"),
        badges
    ])
}

const COMMENT: &str = "INSERT INTO comments (user_id, title_id, season, episode, text, created_at)
    VALUES (1, 1, 1, 2, 'So quiet', now())";

#[tokio::test]
async fn an_import_keeps_what_nobody_else_may_know_yet() {
    for (rows, shown) in [
        (
            SOON.to_owned(),
            json!([["want_to_watch", 0, null], ["want_to_watch", 0]]),
        ),
        (
            format!("{SOON}{BEGAN}"),
            json!([["watching", 1, 1], ["watching", 1]]),
        ),
    ] {
        let server = server(&rows).await;
        let done = import(&server, PLAIN, &file()).await;
        assert_eq!(done, json!({"library_entries": 1, "episodes": 2}));
        server.settled().await;
        server.schema.run(COMMENT).await;
        let (_, own) = ask(&server, PLAIN, ("GET /media", "")).await;
        let own = json!([
            own[0]["episodes_watched"],
            own[0]["current_episode"],
            own[0]["status"]
        ]);
        assert_eq!(own, json!([2, 2, "watching"]));
        let grade = "SELECT rating::text FROM episode_watches WHERE episode = 2";
        assert_eq!(server.schema.lines(grade).await, ["90"]);
        let hidden = json!([shown[0], shown[1], [false, null], false, []]);
        assert_eq!(seen(&server).await, hidden);
        let airs = "UPDATE episodes SET air_date = '2020-01-01'";
        server.schema.run(airs).await;
        let told = json!([["watching", 2, 2], ["watching", 2], [true, 90], true, []]);
        assert_eq!(seen(&server).await, told);
        server.stop().await.remove().await;
    }
}

/// The same of another service's file, which has no grades.
#[tokio::test]
async fn an_import_from_tv_time_tells_nobody_else_either() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, &format!("{SOON}{BEGAN}")).await;
    let file = tv_time(&[
        series(&["100,Dark,0"]),
        episodes(&["100,1,1,2020-01-03 20:00:00", "100,1,2,2020-01-04 20:00:00"]),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["episodes"], json!(2), "{done}");
    server.settled().await;
    server.schema.run(COMMENT).await;
    let (_, own) = ask(&server, PLAIN, ("GET /media", "")).await;
    assert_eq!(own[0]["episodes_watched"], 2);
    let hidden = json!([
        ["watching", 1, 1],
        ["watching", 1],
        [false, null],
        false,
        []
    ]);
    assert_eq!(seen(&server).await, hidden);
    let airs = "UPDATE episodes SET air_date = '2020-01-01'";
    server.schema.run(airs).await;
    let told = json!([["watching", 2, 2], ["watching", 2], [true, null], false, []]);
    assert_eq!(seen(&server).await, told);
    server.stop().await.remove().await;
}

/// An import counts what it brought as changed when it ends. Not for others, if it is an early watch.
#[tokio::test]
async fn an_entry_that_was_there_keeps_its_place_for_others() {
    let had = "INSERT INTO media_items (id, user_id, title_id, status, current_season, current_episode,
            episodes_watched, is_favorite, created_at, updated_at)
            VALUES (50, 1, 1, 'watching', 1, 1, 1, false, '2020-01-01', '2020-02-01');
        INSERT INTO episode_watches (media_item_id, season, episode, watched_at) VALUES (50, 1, 1, '2020-01-03');";
    let server = server(&format!("{SOON}{BEGAN}{had}")).await;
    let told = async || {
        let (_, library) = ask(&server, FULL, ("GET /users/1/media", "")).await;
        json!([library[0]["episodes_watched"], library[0]["updated_at"]])
    };
    let before = told().await;
    let done = import(&server, PLAIN, &file()).await;
    assert_eq!(done["episodes"], 1, "{done}");
    let (_, own) = ask(&server, PLAIN, ("GET /media", "")).await;
    assert_eq!(own[0]["episodes_watched"], 2);
    assert_ne!(own[0]["updated_at"], before[1]);
    assert_eq!(told().await, before);
    server.stop().await.remove().await;
}

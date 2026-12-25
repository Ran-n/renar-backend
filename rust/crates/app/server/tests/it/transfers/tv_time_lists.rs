/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.581391
+ Revised: 	2026/12/25 22:37:53.086997
*/

//! What an import of TV Time's makes of its lists, comments and rewatches.

use renar_fake_service::FakeService;
use serde_json::json;

use super::tv_time::{answer, beside, episodes, films, series, table, tv_time};
use super::{PLAIN, import};

const LISTS: &str = "SELECT name || ': ' || coalesce(string_agg(title, ', ' ORDER BY position), '')
    FROM lists LEFT JOIN list_items ON list_id = lists.id
    LEFT JOIN titles ON titles.id = list_items.title_id GROUP BY lists.id ORDER BY lists.id";

/// Lists of titles followed or not, one without a name, and one that is no list.
fn some_lists() -> Vec<u8> {
    let head = "objects,s_key,type,name,created_at";
    let mixed = "[map[created_at:1.6e+09 id:100 type:series uuid:x] map[type:movie uuid:h] \
        map[id:101 type:series] map[type:movie uuid:dead] map[id:404 type:series] map[id:100 \
        type:series] map[type:movie uuid:u]]";
    let rows = [
        head.to_owned(),
        format!("{mixed},one,list, Mixed ,2023-01-12 00:00:00"),
        ",favorite-movies,list,,".to_owned(),
        "[map[id:100 type:series]],two,list,,2023-01-12 00:00:00".to_owned(),
        ",three,list,,lately".to_owned(),
        format!("{mixed},collection,,All,"),
    ];
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    tv_time(&[
        series(&["100,Dark,0"]),
        films(&[
            "Heat,watch,,1995-01-01,2020-01-01 00:00:00,h",
            "Unheard of,like,,,,u",
        ]),
        table("lists-prod-lists", &rows),
    ])
}

#[tokio::test]
async fn lists_come_in_with_titles_nobody_follows() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let file = some_lists();
    let done = import(&server, PLAIN, &file).await;
    let all = json!({"shows": 1, "movies": 2, "lists": 4, "list_items": 5, "list_items_skipped": 3,
        "unmatched": ["Unheard of"]});
    assert_eq!(done, all);
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(
        (&again["lists_updated"], &again["list_items"]),
        (&json!(4), &json!(null))
    );
    let schema = server.stop().await;
    let lists = [
        "Mixed: Dark, Heat, Severance, Unheard of",
        "Favorite Movies: ",
        "Imported list (2023-01-12): Dark",
        "Imported list (unknown): ",
    ];
    assert_eq!(schema.lines(LISTS).await, lists);
    let entries = "SELECT string_agg(title, ', ' ORDER BY title) FROM media_items
        JOIN titles ON titles.id = title_id";
    let followed = "Dark, Heat, Unheard of";
    assert_eq!(
        schema.lines(entries).await,
        [followed],
        "to be in a list isn't to be followed"
    );
    schema.remove().await;
}

/// Comments on series, episodes and films, with answers, and some that belong nowhere.
fn some_comments() -> Vec<u8> {
    let deep: Vec<String> = (1..10)
        .map(|n| format!("{},{},100,deep {n},", 50 + n, 49 + n))
        .collect();
    let mut on_series = vec![
        "id,parent_comment_id,tv_show_id,comment,created_at",
        "2,1,100,an answer,2020-01-02 00:00:00",
        "1,,100,\"a start, with a comma\",2020-01-01 00:00:00",
        "3,99,100,to someone else,",
        "4,,999,on nothing here,",
        "5,,100, ,",
        "50,,100,deep 0,",
    ];
    on_series.extend(deep.iter().map(String::as_str));
    tv_time(&[
        series(&["100,Dark,0"]),
        films(&["Heat,watch,,1995-01-01,2020-01-01 00:00:00,h"]),
        table("show_comment", &on_series),
        table(
            "episode_comment",
            &[
                "id,parent_comment_id,tv_show_name,episode_season_number,episode_number,comment,created_at",
                "1,,Dark,1,2,on an episode,",
                "2,1,Dark,1,2,beneath it,",
                "3,,Dark,1,,on half of one,",
            ],
        ),
        table(
            "comments-prod-comments",
            &[
                "uuid,parent_uuid,type,movie_name,text,created_at",
                "a,,comment,heat,on a film,",
                "b,a,reply,Heat,beneath that,",
                "c,a,like,Heat,,",
                "d,,comment,Ran,on another,",
            ],
        ),
    ])
}

#[tokio::test]
async fn comments_come_in_with_the_answers_to_their_owners_own() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let file = some_comments();
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(
        (&done["comments"], &done["comments_skipped"]),
        (&json!(14), &json!(7))
    );
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(
        (&again["comments"], &again["comments_skipped"]),
        (&json!(null), &json!(7))
    );
    let schema = server.stop().await;
    let written = "SELECT concat_ws(' ', own.text, 'to', coalesce(above.text, title), own.season,
        own.episode) FROM comments AS own LEFT JOIN comments AS above ON above.id = own.parent_id
        LEFT JOIN titles ON titles.id = own.title_id WHERE own.text NOT LIKE 'deep%'
        ORDER BY own.text COLLATE \"C\"";
    let kept = [
        "a start, with a comma to Dark",
        "an answer to a start, with a comma",
        "beneath it to on an episode",
        "beneath that to on a film",
        "on a film to Heat",
        "on an episode to Dark 1 2",
    ];
    assert_eq!(schema.lines(written).await, kept);
    let deepest = "SELECT max(text) FROM comments WHERE text LIKE 'deep%'";
    assert_eq!(schema.lines(deepest).await, ["deep 7"]);
    schema.remove().await;
}

#[tokio::test]
async fn rewatches_are_topped_up_to_what_the_file_says() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let again = |rows: &[&str]| {
        let head = "cpt,created_at,updated_at,tv_show_name,episode_season_number,episode_number";
        tv_time(&[
            series(&["100,Dark,0"]),
            episodes(&["100,1,1,2020-01-01 10:00:00"]),
            table("rewatched_episode", &[&[head], rows].concat()),
        ])
    };
    let first = again(&[
        "2,2020-02-01 00:00:00,2020-02-02 00:00:00,Dark,1,1",
        "x,,,Dark,1,1",
        "0,,,Dark,1,1",
        "1,,,Nowhere,1,1",
        "1,,,Dark,,1",
    ]);
    let done = import(&server, PLAIN, &first).await;
    let all =
        json!({"shows": 1, "episodes": 1, "rewatches": 2, "rewatches_skipped": 4, "unmatched": []});
    assert_eq!(done, all);
    // Three in all, two rows of one episode count once, and an episode only seen again was seen.
    let more = again(&[
        "3,,,Dark,1,1",
        "3,,,Dark,1,1",
        "1,2020-03-01 00:00:00,,Dark,1,2",
    ]);
    let done = import(&server, PLAIN, &more).await;
    assert_eq!(done, json!({"skipped": 1, "rewatches": 2, "unmatched": []}));
    let schema = server.stop().await;
    let events = "SELECT episode || ' ' || count(*) || ' ' || count(is_initial) FROM watch_events
        GROUP BY episode ORDER BY episode";
    assert_eq!(schema.lines(events).await, ["1 3 0", "2 1 0"]);
    let entry = "SELECT concat_ws(' ', status, episodes_watched, current_episode,
        (last_watched_at AT TIME ZONE 'UTC')::date > '2020-03-01') FROM media_items";
    assert_eq!(schema.lines(entry).await, ["completed 2 2 t"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_file_cant_ask_for_rewatches_without_end() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, "").await;
    let head = "cpt,tv_show_name,episode_season_number,episode_number".to_owned();
    let every = (0..150).map(|episode| format!("2000000000,Dark,1,{episode}"));
    let rows: Vec<String> = std::iter::once(head).chain(every).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let file = tv_time(&[series(&["100,Dark,0"]), table("rewatched_episode", &rows)]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["rewatches"], json!(100_000));
    assert_eq!(done["rewatches_skipped"], json!(50_000));
    let schema = server.stop().await;
    assert_eq!(
        schema
            .lines("SELECT count(*)::text FROM watch_events")
            .await,
        ["100000"]
    );
    schema.remove().await;
}

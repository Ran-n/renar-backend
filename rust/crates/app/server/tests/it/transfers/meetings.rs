/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 10:02:07.703681
+ Revised: 	2026/12/28 13:19:17.817503
*/

//! An import that meets a relink, a suspension or a grade of the same account: each takes the entry,
//! the account and the title in that order, so one waits and none is ended.

use renar_fake_service::FakeService;
use serde_json::{Value, json};

use super::tv_time::{answer, beside, episodes, films, series, table, tv_time};
use super::{PLAIN, ended, renar, send};
use crate::held::until_it_waits_for;
use crate::running::Running;

/// Series 1 is the account's, and series 2 is known here.
const TITLES: &str = "INSERT INTO titles (id, media_type, tmdb_id, title, total_episodes, created_at,
        updated_at)
    VALUES (1, 'tv_show', 555, 'Dark', 9, now(), now()), (2, 'tv_show', 556, 'Severance', 9, now(), now()),
        (3, 'tv_show', 777, 'Attack on Titan', 90, now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (1, 1, 1, 'watching', 0, false, now(), now()),
        (3, 1, 3, 'watching', 0, false, now(), now());
    SELECT setval('media_items_id_seq', 10);";

/// The import goes through the entry it finds, and waits to make the next one, whose account somebody
/// has: they get its title too.
async fn makes_an_entry_beside_a_relink(server: Running, file: &[u8]) {
    let hold = "BEGIN; SELECT FROM media_items WHERE id = 1 FOR UPDATE";
    let before = server.schema.stay(hold).await;
    assert_eq!(send(&server, PLAIN, file).await.0, 202);
    until_it_waits_for(&server.schema, "media_items").await;
    let hold = "BEGIN; SELECT FROM users WHERE id = 1 FOR NO KEY UPDATE";
    let mut relink = server.schema.stay(hold).await;
    drop(before);
    until_it_waits_for(&server.schema, "users").await;
    let next = "SELECT FROM titles WHERE id = 2 FOR NO KEY UPDATE NOWAIT; COMMIT";
    assert!(relink.tries(next).await, "nobody has the title yet");
    let told = ended(&server, PLAIN).await;
    assert_eq!(told["error"], Value::Null, "{told}");
    let entries = "SELECT title_id::text FROM media_items WHERE user_id = 1 ORDER BY 1";
    assert_eq!(server.schema.lines(entries).await, ["1", "2", "3"]);
    server.stop().await.remove().await;
}

#[tokio::test]
async fn a_new_entry_of_an_export_waits_for_the_account_first() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, TITLES).await;
    let row = |number: &str| {
        json!({"source": "series", "ref": number, "title": "x", "status": "watching",
            "rating": 80, "episode_watches": []})
    };
    let mut found = row("555");
    found["rating"] = Value::Null;
    let file = renar(&json!({"library": [found, row("556")]}));
    makes_an_entry_beside_a_relink(server, &file).await;
}

#[tokio::test]
async fn a_new_entry_of_tv_times_waits_for_the_account_first() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, TITLES).await;
    let file = tv_time(&[series(&["100,Dark,0", "101,Severance,0"])]);
    makes_an_entry_beside_a_relink(server, &file).await;
}

/// The grade of an entry that is there: whoever has the account may want its title.
#[tokio::test]
async fn a_grade_out_of_a_file_waits_for_the_account_first() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, TITLES).await;
    let row = json!({"source": "series", "ref": "555", "title": "x", "status": "watching",
        "rating": 80, "episode_watches": [{"season": 1, "episode": 1}]});
    let hold = "BEGIN; SELECT FROM media_items WHERE id = 1 FOR UPDATE";
    let before = server.schema.stay(hold).await;
    assert_eq!(
        send(&server, PLAIN, &renar(&json!({"library": [row]})))
            .await
            .0,
        202
    );
    until_it_waits_for(&server.schema, "media_items").await;
    let hold = "BEGIN; SELECT FROM users WHERE id = 1 FOR NO KEY UPDATE";
    let mut ban = server.schema.stay(hold).await;
    drop(before);
    until_it_waits_for(&server.schema, "users").await;
    let next = "SELECT FROM titles WHERE id = 1 FOR NO KEY UPDATE NOWAIT; COMMIT";
    assert!(ban.tries(next).await, "nobody has the title yet");
    let told = ended(&server, PLAIN).await;
    assert_eq!(told["error"], Value::Null, "{told}");
    server.stop().await.remove().await;
}

/// Somebody has the entry of a series and then grades it, while a special of it is attached.
#[tokio::test]
async fn a_special_waits_for_the_entry_before_its_title() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, TITLES).await;
    let hold = "BEGIN; SELECT FROM media_items WHERE id = 3 FOR UPDATE";
    let mut grade = server.schema.stay(hold).await;
    let special = "\"Attack on Titan - Wall Sina, Goodbye\",watch,,,2020-01-01 10:00:00,a";
    let file = tv_time(&[films(&[special]), episodes(&[])]);
    assert_eq!(send(&server, PLAIN, &file).await.0, 202);
    until_it_waits_for(&server.schema, "media_items").await;
    let next = "SELECT FROM titles WHERE id = 3 FOR NO KEY UPDATE NOWAIT; COMMIT";
    assert!(grade.tries(next).await, "nobody has the title yet");
    let told = ended(&server, PLAIN).await;
    let summary = &told["summary"];
    let counts = (&summary["episodes"], &summary["errors"]);
    assert_eq!(counts, (&json!(1), &json!(0)), "{told}");
    server.stop().await.remove().await;
}

/// Two of the account's titles, each with a comment of its own that was imported before.
const COMMENTED: &str =
    "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
        created_at, updated_at) VALUES (2, 1, 2, 'watching', 0, false, now(), now());
    INSERT INTO comments (id, user_id, title_id, text, created_at)
        VALUES (1, 1, 1, 'one', now()), (2, 1, 2, 'two', now());
    SELECT setval('comments_id_seq', 10);";

/// Imports a file whose rows name the second of two things first, while somebody has the first and then wants
/// the second.
async fn takes_by_number(table: &str, file: &[u8]) {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, &format!("{TITLES}{COMMENTED}")).await;
    let hold = format!("BEGIN; SELECT FROM {table} WHERE id = 1 FOR UPDATE");
    let mut other = server.schema.stay(&hold).await;
    assert_eq!(send(&server, PLAIN, file).await.0, 202);
    until_it_waits_for(&server.schema, table).await;
    let next = format!("SELECT FROM {table} WHERE id = 2 FOR UPDATE NOWAIT; COMMIT");
    assert!(
        other.tries(&next).await,
        "the second of {table} is held before the first"
    );
    let told = ended(&server, PLAIN).await;
    assert_eq!(
        (&told["error"], &told["summary"]["comments"]),
        (&Value::Null, &json!(2)),
        "{told}"
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn answers_out_of_an_export_hold_what_they_answer_by_number() {
    let on = |id: i32, number: &str, text: &str| json!({"id": id, "source": "series", "ref": number, "title": "x", "text": text});
    let to = |id: i32, parent: i32| json!({"id": id, "parent_id": parent, "text": format!("to {parent}")});
    let comments = [on(1, "555", "one"), on(2, "556", "two"), to(3, 2), to(4, 1)];
    takes_by_number("comments", &renar(&json!({ "comments": comments }))).await;
}

const COMMENTS: &str = "id,parent_comment_id,tv_show_id,comment,created_at";

#[tokio::test]
async fn answers_out_of_tv_times_hold_what_they_answer_by_number() {
    let rows = [
        COMMENTS,
        "1,,100,one,",
        "2,,101,two,",
        "3,2,100,to two,",
        "4,1,100,to one,",
    ];
    let both = series(&["100,Dark,0", "101,Severance,0"]);
    takes_by_number("comments", &tv_time(&[both, table("show_comment", &rows)])).await;
}

#[tokio::test]
async fn comments_out_of_tv_times_hold_their_titles_by_number() {
    let rows = [COMMENTS, "1,,101,newer,", "2,,100,older,"];
    let both = series(&["100,Dark,0", "101,Severance,0"]);
    takes_by_number("titles", &tv_time(&[both, table("show_comment", &rows)])).await;
}

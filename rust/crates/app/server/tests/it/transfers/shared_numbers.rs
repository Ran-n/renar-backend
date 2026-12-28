/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 02:50:52.717056
+ Revised: 	2026/12/28 04:41:26.037999
*/

//! What the numbers in a file may do to titles, which are everybody's, and what they must do for
//! the one whose file it is: nothing is there twice, however often it is brought in.

use renar_fake_service::{Canned, FakeService};
use renar_platform_database::{Fill, Identity, NewEntry, TitleSpec};
use serde_json::json;

use super::tv_time::{answer, beside, beside_both, episodes, series, table, tv_time, tvdb_answer};
use super::{FULL, PLAIN, ended, import, send, server};
use crate::held;

/// Series 200 of `TheTVDB`, named by a file and followed by account 1 alone, with two episodes
/// seen, notes and an episode the catalogue has. The film catalogue's series 2000 is account 2's.
const TWO: &str =
    "INSERT INTO titles (id, media_type, tmdb_id, tvdb_id, title, created_at, updated_at)
        VALUES (1, 'tv_show', NULL, 200, 'Nonsense', now(), now()),
            (2, 'tv_show', 2000, NULL, 'Known now', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, notes,
            created_at, updated_at)
        VALUES (1, 1, 1, 'watching', 2, false, 'my notes', now(), now()),
            (2, 2, 2, 'watching', 0, false, NULL, now(), now());
    SELECT setval('media_items_id_seq', 10);
    INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at)
        VALUES (1, 1, 1, 80, now()), (1, 7, 9, NULL, now());
    INSERT INTO episodes (title_id, season, episode_number, name, updated_at)
        VALUES (1, 7, 9, 'Planted', now()), (2, 1, 1, 'Its first', now());";
const TITLES: &str = "SELECT concat_ws(' ', titles.id, tmdb_id, tvdb_id, title,
        (SELECT string_agg(name, ',') FROM episodes WHERE title_id = titles.id)) FROM titles
    ORDER BY titles.id";
const SEEN: &str = "SELECT concat_ws(' ', user_id, title_id, notes, season, episode,
        episode_watches.rating) FROM media_items
    LEFT JOIN episode_watches ON media_item_id = media_items.id ORDER BY 1";
const REDIRECTS: &str = "SELECT old_id::text FROM title_redirects";

/// The film catalogue once it knows series 200.
fn knows_it() -> impl Future<Output = FakeService> {
    let catalogue = FakeService::start(|asked| match asked.path.as_str() {
        "/find/200" => Canned::json(
            200,
            &json!({"tv_results": [{"id": 2000, "name": "Known now"}]}),
        ),
        _ => answer(asked),
    });
    async { catalogue.await.expect("a service") }
}

/// Nobody else uses the title given up, but others use the one with the number: it takes nothing.
#[tokio::test]
async fn a_file_joins_no_title_of_its_owners_to_one_that_others_use() {
    let catalogue = knows_it().await;
    let server = beside(&catalogue, TWO).await;
    let file = tv_time(&[
        series(&["200,Known now,0"]),
        episodes(&["200,1,1,", "200,1,2,"]),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"updated": 1, "episodes": 1, "unmatched": []}));
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"skipped": 1, "unmatched": []}));
    let schema = server.stop().await;
    let titles = ["1 200 Nonsense Planted", "2 2000 Known now Its first"];
    assert_eq!(schema.lines(TITLES).await, titles);
    let seen = [
        "1 2 my notes 1 1 80",
        "1 2 my notes 1 2",
        "1 2 my notes 7 9",
        "2 2",
    ];
    assert_eq!(schema.lines(SEEN).await, seen);
    assert!(schema.lines(REDIRECTS).await.is_empty());
    let grades = "SELECT concat_ws(' ', title_id, rating_sum, rating_count)
        FROM episode_rating_aggregates";
    // Totals of nobody's grades would keep the title given up for ever.
    assert_eq!(schema.lines(grades).await, ["2 80 1"]);
    schema.remove().await;
}

/// The name in a file finds a series whose number at `TheTVDB` may be any other's.
#[tokio::test]
async fn a_name_alone_writes_no_number_down() {
    let first = "INSERT INTO titles (id, media_type, tvdb_id, title, created_at, updated_at)
            VALUES (1, 'tv_show', 300, 'Only there', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (1, 1, 'watching', 0, false, now(), now());";
    let file = tv_time(&[series(&["300,Dark,0"]), episodes(&["300,1,1,"])]);
    for (first, titles) in [
        ("", ["555 Dark"].as_slice()),
        (first, &["300 Only there", "555 Dark"]),
    ] {
        let catalogue = FakeService::start(answer).await.expect("a service");
        let server = beside(&catalogue, first).await;
        let done = import(&server, PLAIN, &file).await;
        assert_eq!(done["episodes"], json!(1), "{done}");
        let again = import(&server, PLAIN, &file).await;
        assert_eq!(again, json!({"skipped": 1, "unmatched": []}));
        let schema = server.stop().await;
        let known = "SELECT concat_ws(' ', tmdb_id, tvdb_id, title) FROM titles ORDER BY id";
        assert_eq!(schema.lines(known).await, titles);
        let followed = "SELECT tmdb_id::text FROM media_items JOIN titles ON titles.id = title_id";
        assert_eq!(schema.lines(followed).await, ["555"]);
        schema.remove().await;
    }
}

/// The same file again while no catalogue answers: the name has to do, unless the series that has
/// it goes by another number.
#[tokio::test]
async fn a_series_found_by_its_name_is_found_again_when_no_catalogue_answers() {
    let file = tv_time(&[series(&["300,Dark,0"]), episodes(&["300,1,1,"])]);
    for (number, done, follows) in [
        ("NULL", json!({"skipped": 1, "unmatched": ["Dark"]}), "1"),
        (
            "100",
            json!({"shows": 1, "episodes": 1, "unmatched": ["Dark"]}),
            "2",
        ),
    ] {
        let first = format!(
            "INSERT INTO titles (id, media_type, tmdb_id, tvdb_id, title, created_at, updated_at)
                VALUES (1, 'tv_show', 555, {number}, 'Dark', now(), now());
            SELECT setval('titles_id_seq', 10);
            INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
                created_at, updated_at) VALUES (1, 1, 1, 'watching', 1, false, now(), now());
            SELECT setval('media_items_id_seq', 10);
            INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
                VALUES (1, 1, 1, now());"
        );
        let server = server(&first).await;
        assert_eq!(import(&server, PLAIN, &file).await, done);
        let schema = server.stop().await;
        let count = "SELECT count(*)::text FROM media_items";
        assert_eq!(schema.lines(count).await, [follows]);
        schema.remove().await;
    }
}

/// Another name of a series at `TheTVDB` is as good as its number.
#[tokio::test]
async fn a_name_of_thetvdbs_ties_the_two_numbers() {
    let tvdb = FakeService::start(tvdb_answer).await.expect("a service");
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside_both((&catalogue, &tvdb), "").await;
    import(&server, PLAIN, &tv_time(&[series(&["201,Elsewhere,0"])])).await;
    let schema = server.stop().await;
    let titles = ["1 91 201 A series by another name"];
    assert_eq!(schema.lines(TITLES).await, titles);
    schema.remove().await;
}

/// A series that is only in a list was known by one number, and by now has the other: it is in the
/// list once, whoever else has it, and whether or not somebody added it under the new one.
#[tokio::test]
async fn a_series_in_a_list_is_never_there_twice() {
    let own = "INSERT INTO titles (id, media_type, tvdb_id, title, created_at, updated_at)
            VALUES (1, 'tv_show', 200, 'Only there', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO lists (id, user_id, name, created_at, updated_at)
            VALUES (1, 1, 'Mine', now(), now()), (2, 2, 'Theirs', now(), now());
        INSERT INTO list_items (list_id, title_id, position, created_at) VALUES (1, 1, 0, now());";
    let theirs = "INSERT INTO list_items (list_id, title_id, position, created_at)
        VALUES (2, 1, 0, now());";
    let known = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
        VALUES (2, 'tv_show', 2000, 'Known now', now(), now());";
    let lists = table(
        "lists-prod-lists",
        &[
            "objects,s_key,type,name,created_at",
            "[map[id:200 type:series]],one,list,Mine,2023-01-12 00:00:00",
        ],
    );
    let listed = tv_time(std::slice::from_ref(&lists));
    let followed = tv_time(&[series(&["200,Known now,0"]), lists]);
    let rows = "SELECT concat_ws(' ', list_id, title_id, tmdb_id, tvdb_id) FROM list_items
        JOIN titles ON titles.id = title_id ORDER BY 1";
    let (one, both) = ("1 1 2000 200", "2 1 2000 200");
    let (moved, stays) = ("1 2 2000", "2 1 200");
    for (file, more, kept) in [
        (&listed, String::new(), [one].as_slice()),
        (&listed, theirs.to_owned(), &[one, both]),
        (&listed, known.to_owned(), &[moved]),
        (&listed, format!("{theirs} {known}"), &[moved, stays]),
        (&followed, String::new(), &[one]),
        (&followed, known.to_owned(), &[moved]),
    ] {
        let catalogue = knows_it().await;
        let server = beside(&catalogue, &format!("{own} {more}")).await;
        import(&server, PLAIN, file).await;
        let schema = server.stop().await;
        assert_eq!(schema.lines(rows).await, kept, "{more}");
        assert!(schema.lines(REDIRECTS).await.is_empty());
        schema.remove().await;
    }
}

/// Somebody adds the title while an import is about to give it a number: the import waits, and
/// sees that it isn't its owner's alone.
#[tokio::test]
async fn a_title_that_somebody_adds_meanwhile_gets_no_number() {
    let first = "INSERT INTO titles (id, media_type, title, title_key, created_at, updated_at)
            VALUES (1, 'tv_show', 'Dark', 'dark', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (1, 1, 'watching', 0, false, now(), now());";
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, first).await;
    let database = held::beside(&server.schema);
    let mut adding = database.begin().await.expect("a connection");
    let title = adding.lock_title(1).await.expect("it is read");
    let entry = NewEntry {
        user_id: FULL,
        title_id: title.expect("a title").id,
        ..NewEntry::default()
    };
    adding.add_entry(&entry).await.expect("an entry");
    let (status, _) = send(&server, PLAIN, &tv_time(&[series(&["101,Dark,0"])])).await;
    assert_eq!(status, 202);
    held::until_one_waits_for(&server.schema, "'titles'::regclass").await;
    adding.commit().await.expect("it is added");
    ended(&server, PLAIN).await;
    database.close().await;
    let schema = server.stop().await;
    assert_eq!(schema.lines(TITLES).await, ["1 Dark", "11 556 Severance"]);
    let whose = "SELECT user_id || ' ' || title_id FROM media_items ORDER BY 1";
    assert_eq!(schema.lines(whose).await, ["1 11", "2 1"]);
    schema.remove().await;
}

/// The other way round: whoever adds a title by its name while an import gives that one a number
/// gets a title of that name, not what the import made of it.
#[tokio::test]
async fn whoever_adds_a_name_that_is_being_numbered_gets_that_name() {
    let first = "INSERT INTO titles (id, media_type, title, title_key, created_at, updated_at)
            VALUES (1, 'film', 'Dark', 'dark', now(), now());
        SELECT setval('titles_id_seq', 10);";
    let server = server(first).await;
    let database = held::beside(&server.schema);
    let mut numbering = database.begin().await.expect("a connection");
    numbering.lock_title(1).await.expect("it is held");
    let fill = Fill {
        title: Some("Severance".to_owned()),
        ..Fill::default()
    };
    let given = numbering.give_number(1, Identity::Tmdb(556), &fill).await;
    assert!(given.expect("it is written"));
    let mut adding = database.begin().await.expect("a connection");
    let spec = TitleSpec {
        title: "Dark".to_owned(),
        ..TitleSpec::default()
    };
    let numbered = async {
        held::until_one_waits_for(&server.schema, "'titles'::regclass").await;
        numbering.commit().await.expect("it is numbered");
    };
    let (added, ()) = tokio::join!(adding.find_or_create_title(&spec), numbered);
    let added = added.expect("a title");
    assert_eq!((added.title.as_str(), added.tmdb_id), ("Dark", None));
    adding.commit().await.expect("it is kept");
    database.close().await;
    let schema = server.stop().await;
    assert_eq!(schema.lines(TITLES).await, ["1 556 Severance", "11 Dark"]);
    schema.remove().await;
}

/// The import moves what the account has to the title with the number, while the account grades it, and
/// while somebody who holds that title wants the other one too.
#[tokio::test]
async fn an_entry_moves_beside_others_who_hold_it_or_its_titles() {
    let file = tv_time(&[series(&["200,Known now,0"]), episodes(&["200,1,2,"])]);
    let others = [
        (
            "media_items",
            "SELECT FROM media_items WHERE id = 1 FOR UPDATE",
            "UPDATE media_items SET rating = 90 WHERE id = 1",
        ),
        (
            "titles",
            "SELECT FROM titles WHERE id = 2 FOR NO KEY UPDATE",
            "SELECT FROM titles WHERE id = 1 FOR NO KEY UPDATE",
        ),
    ];
    for (table, first, next) in others {
        let catalogue = knows_it().await;
        let server = beside(&catalogue, TWO).await;
        let mut other = server.schema.stay(&format!("BEGIN; {first}")).await;
        let go_on = async {
            held::until_one_waits_for(&server.schema, &format!("'{table}'::regclass")).await;
            other.tries(&format!("{next}; COMMIT")).await
        };
        let (done, went_on) = tokio::join!(import(&server, PLAIN, &file), go_on);
        assert!(went_on, "{first}");
        let expected = json!({"updated": 1, "episodes": 1, "unmatched": []});
        assert_eq!(done, expected, "{first}");
        let schema = server.stop().await;
        let theirs = "SELECT title_id::text FROM media_items WHERE user_id = 1";
        assert_eq!(schema.lines(theirs).await, ["2"], "{first}");
        schema.remove().await;
    }
}

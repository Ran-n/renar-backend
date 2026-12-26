/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:44:38.128258
+ Revised: 	2026/12/26 01:26:08.782364
*/

//! What an import may do to titles and authors, which are everybody's.

use renar_fake_service::{Canned, FakeService};
use serde_json::{Value, json};

use super::tv_time::{answer, beside, beside_both, films, series, table, tv_time};
use super::{PLAIN, import, renar, server};
use crate::around::catalogues;
use crate::running::Running;

/// Two titles without a number that accounts 1 and 2 share, a series and a film: both have an
/// entry, a review, a list with it, and comments of their own and in each other's threads.
const SHARED: &str = "INSERT INTO titles (id, media_type, title, title_key, created_at, updated_at)
        VALUES (1, 'tv_show', 'Dark', 'dark', now(), now()), (2, 'film', 'Heat', 'heat', now(), now());
    SELECT setval('titles_id_seq', 10);
    INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite, created_at,
            updated_at)
        SELECT one, title, 'watching', 0, false, now(), now()
        FROM generate_series(1, 2) AS one, generate_series(1, 2) AS title ORDER BY title, one;
    INSERT INTO reviews (user_id, title_id, text, rating, created_at, updated_at)
        VALUES (1, 1, 'mine', 50, now(), now()), (2, 1, 'theirs', 50, now(), now());
    INSERT INTO lists (id, user_id, name, created_at, updated_at)
        VALUES (1, 1, 'mine', now(), now()), (2, 2, 'theirs', now(), now());
    INSERT INTO list_items (list_id, title_id, position, created_at)
        VALUES (1, 1, 0, now()), (2, 1, 0, now());
    INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (1, 1, 1, NULL, 'mine alone', now()), (2, 2, 1, NULL, 'theirs', now()),
            (3, 1, 1, NULL, 'mine and answered', now()), (4, 2, NULL, 3, 'the answer', now()),
            (5, 1, NULL, 1, 'to myself', now());
    SELECT setval('comments_id_seq', 10);";
/// Whose things are on which title.
const WHOSE: &str = "SELECT concat_ws(' ', what, whose, title, tmdb_id, tvdb_id) FROM (
        SELECT 'entry' AS what, user_id AS whose, title_id FROM media_items
        UNION ALL SELECT 'review', user_id, title_id FROM reviews
        UNION ALL SELECT 'list', user_id, title_id FROM list_items JOIN lists ON lists.id = list_id
        UNION ALL SELECT text, user_id, title_id FROM comments WHERE title_id IS NOT NULL
    ) AS things JOIN titles ON titles.id = title_id WHERE media_type = 'tv_show' ORDER BY 1";

/// A series of the file with the name of a shared title and the number of another series.
fn planted() -> Vec<u8> {
    tv_time(&[series(&["101,Dark,1"])])
}

/// A title without a number goes by its name. A file that has that name with another series'
/// number says nothing about what everyone else has under it.
#[tokio::test]
async fn a_file_numbers_no_title_that_others_use() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let server = beside(&catalogue, SHARED).await;
    let file = planted();
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"updated": 1, "unmatched": []}));
    let whose = [
        "entry 1 Severance 556",
        "entry 2 Dark",
        "list 1 Severance 556",
        "list 2 Dark",
        "mine alone 1 Severance 556",
        "mine and answered 1 Dark",
        "review 1 Severance 556",
        "review 2 Dark",
        "theirs 2 Dark",
    ];
    assert_eq!(server.schema.lines(WHOSE).await, whose);
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again, json!({"skipped": 1, "unmatched": []}));
    let schema = server.stop().await;
    assert_eq!(schema.lines(WHOSE).await, whose);
    let redirects = "SELECT old_id::text FROM title_redirects";
    assert!(schema.lines(redirects).await.is_empty());
    schema.remove().await;
}

/// The same when the other series is here already, and the importer has things on both.
#[tokio::test]
async fn a_file_joins_no_title_that_others_use_to_another() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let both = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
            VALUES (3, 'tv_show', 556, 'Severance', now(), now());
        INSERT INTO reviews (user_id, title_id, text, rating, created_at, updated_at)
            VALUES (1, 3, 'known', 90, now(), now());
        INSERT INTO list_items (list_id, title_id, position, created_at) VALUES (1, 3, 1, now());
        INSERT INTO review_likes (review_id, user_id, value) VALUES (1, 2, 1);
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (3, 3, 'watching', 0, false, now(), now());";
    let server = beside(&catalogue, &format!("{SHARED} {both}")).await;
    import(&server, PLAIN, &planted()).await;
    let schema = server.stop().await;
    let whose = [
        "entry 1 Severance 556",
        "entry 2 Dark",
        "entry 3 Severance 556",
        "list 1 Severance 556",
        "list 2 Dark",
        "mine alone 1 Severance 556",
        "mine and answered 1 Dark",
        "review 1 Severance 556",
        "review 2 Dark",
        "theirs 2 Dark",
    ];
    assert_eq!(schema.lines(WHOSE).await, whose);
    let kept = "SELECT text FROM reviews WHERE title_id = 3";
    assert_eq!(schema.lines(kept).await, ["known"]);
    schema.remove().await;
}

#[tokio::test]
async fn a_film_that_others_use_keeps_its_name_and_a_film_of_ones_own_is_numbered() {
    let catalogue = FakeService::start(answer).await.expect("a service");
    let file = tv_time(&[films(&["Heat,watch,,1995-01-01,,a"])]);
    let titles = "SELECT concat_ws(' ', titles.id, tmdb_id, count(media_items.id)) FROM titles
        LEFT JOIN media_items ON title_id = titles.id WHERE media_type = 'film'
        GROUP BY titles.id ORDER BY titles.id";
    let alone = "DELETE FROM status_changes; DELETE FROM media_items WHERE user_id = 2;";
    for (more, kept) in [("", ["2 1", "11 949 1"].as_slice()), (alone, &["2 949 1"])] {
        let server = beside(&catalogue, &format!("{SHARED} {more}")).await;
        import(&server, PLAIN, &file).await;
        let schema = server.stop().await;
        assert_eq!(schema.lines(titles).await, kept);
        schema.remove().await;
    }
}

/// A series known only by its number at `TheTVDB` is found by that number, and the film catalogue
/// by the name in the file: one row must not tie them together for everyone. The importer needs
/// no entry of the series for it.
#[tokio::test]
async fn a_file_gives_no_second_number_to_a_series_that_others_use() {
    let first = "INSERT INTO titles (id, media_type, tvdb_id, title, created_at, updated_at)
            VALUES (1, 'tv_show', 300, 'Only there', now(), now());
        SELECT setval('titles_id_seq', 10);
        INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (2, 1, 'watching', 0, false, now(), now());";
    let own = "INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at) VALUES (1, 1, 'watching', 0, false, now(), now());";
    let catalogue = FakeService::start(answer).await.expect("a service");
    let file = tv_time(&[series(&["300,Dark,0"])]);
    for more in ["", own] {
        let server = beside(&catalogue, &format!("{first} {more}")).await;
        import(&server, PLAIN, &file).await;
        let schema = server.stop().await;
        let whose = ["entry 1 Dark 555", "entry 2 Only there 300"];
        assert_eq!(schema.lines(WHOSE).await, whose);
        schema.remove().await;
    }
}

/// Two people bring in the same series, first while no catalogue answers.
#[tokio::test]
async fn two_people_who_import_the_same_series_both_get_it() {
    let server = server("").await;
    let file = tv_time(&[series(&["100,Dark,1"])]);
    for user in [PLAIN, super::FULL] {
        let done = import(&server, user, &file).await;
        assert_eq!(done, json!({"shows": 1, "unmatched": ["Dark"]}));
    }
    let schema = server.stop().await;
    let both = ["entry 1 Dark 100", "entry 2 Dark 100"];
    assert_eq!(schema.lines(WHOSE).await, both);
    schema.remove().await;
}

/// An author's row is everybody's and takes the name that comes with its id: an id from a file
/// would let the file rename the author.
#[tokio::test]
async fn a_file_renames_no_author() {
    let known = "INSERT INTO authors (name, openlibrary_author_id)
        VALUES ('Jane Austen', 'OL21594A');";
    let server = server(known).await;
    let book = |title: &str| {
        json!({"source": "books", "ref": null, "title": title, "status": "watching",
            "authors": [{"source": "authors", "ref": "OL21594A", "name": "Somebody Else"}]})
    };
    let file = renar(&json!({"library": [book("Mine")], "comments": [book("Another")]}));
    import(&server, PLAIN, &file).await;
    let schema = server.stop().await;
    let authors = "SELECT concat_ws(' ', openlibrary_author_id, name) FROM authors ORDER BY id";
    let kept = ["OL21594A Jane Austen", "Somebody Else"];
    assert_eq!(schema.lines(authors).await, kept);
    schema.remove().await;
}

/// A row of a file that only its name leads to an entry says nothing about the series that entry
/// is of, when that has another number.
#[tokio::test]
async fn a_series_gets_its_name_and_episodes_by_its_number_alone() {
    let series_of = |name: &str| json!({"data": {"name": name}});
    let episode = |number: i32, name: &str| json!({"data": {"episodes": [{"seasonNumber": 1, "number": number, "name": name}]}});
    let tvdb = FakeService::start(move |asked| match asked.path.as_str() {
        "/login" => Canned::json(200, &json!({"data": {"token": "made-up"}})),
        "/series/300/extended" => Canned::json(200, &series_of("Its real name")),
        "/series/300/episodes/default" => Canned::json(200, &episode(1, "Its own")),
        "/series/301/extended" => Canned::json(200, &series_of("Another series")),
        "/series/301/episodes/default" => Canned::json(200, &episode(2, "Another's")),
        _ => Canned::json(404, &json!({})),
    });
    let tvdb = tvdb.await.expect("a service");
    let nothing = json!({"tv_results": [], "results": []});
    let films = FakeService::start(move |_| Canned::json(200, &nothing));
    let films = films.await.expect("a service");
    let known = "INSERT INTO titles (media_type, tvdb_id, title, created_at, updated_at)
        VALUES ('tv_show', 300, 'What a file called it', now(), now());";
    let server = beside_both((&films, &tvdb), &format!("{SHARED} {known}")).await;
    let file = tv_time(&[series(&["300,Dark,0", "301,Dark,0"])]);
    import(&server, PLAIN, &file).await;
    let schema = server.stop().await;
    let numbered = "SELECT concat_ws(' ', tvdb_id, title, name) FROM titles
        LEFT JOIN episodes ON title_id = titles.id WHERE tvdb_id IS NOT NULL ORDER BY 1";
    assert_eq!(schema.lines(numbered).await, ["300 Its real name Its own"]);
    schema.remove().await;
}

/// The first file to bring a book in names it only until its catalogue answers.
#[tokio::test]
async fn a_book_takes_its_name_from_its_catalogue_once_that_answers() {
    let first =
        "INSERT INTO titles (media_type, openlibrary_work_id, title, created_at, updated_at)
        VALUES ('book', 'OL66562W', 'Not its name', now(), now());";
    let books = FakeService::start(|asked| match asked.path.as_str() {
        "/works/OL66562W.json" => {
            Canned::json(200, &json!({"key": "/works/OL66562W", "title": "Emma"}))
        }
        "/search.json" => Canned::json(200, &json!({"docs": []})),
        _ => Canned::json(404, &json!({})),
    });
    let books = books.await.expect("a service");
    let outside = catalogues(("http://127.0.0.1:9", books.address()));
    let server = Running::beside(outside, first).await;
    let row =
        json!({"source": "books", "ref": "OL66562W", "title": "Nor this", "status": "watching"});
    import(&server, PLAIN, &renar(&json!({"library": [row]}))).await;
    let schema = server.stop().await;
    assert_eq!(schema.lines("SELECT title FROM titles").await, ["Emma"]);
    schema.remove().await;
}

const FUTURE: &str = "SELECT count(*) || ' ' || bool_and(created_at <= now()) FROM comments";

/// A comment dated in the years to come would stay above everybody's until then.
#[tokio::test]
async fn no_comment_is_from_the_future() {
    let server = server("").await;
    let of = |id: i32, parent: Value| {
        json!({"id": id, "parent_id": parent, "source": "films", "ref": null, "title": "Heat",
            "text": format!("number {id}"), "created_at": "2999-01-01T00:00:00Z"})
    };
    let file = renar(&json!({"comments": [of(1, Value::Null), of(2, json!(1))]}));
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"comments": 2}));
    assert_eq!(import(&server, PLAIN, &file).await, json!({}));
    assert_eq!(server.schema.lines(FUTURE).await, ["2 true"]);
    let file = tv_time(&[
        series(&["100,Dark,0"]),
        table(
            "show_comment",
            &[
                "id,parent_comment_id,tv_show_id,comment,created_at",
                "1,,100,first,2999-01-01 00:00:00",
                "2,1,100,second,2999-01-01 00:00:00",
            ],
        ),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["comments"], json!(2), "{done}");
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again["comments"], Value::Null, "{again}");
    let schema = server.stop().await;
    assert_eq!(schema.lines(FUTURE).await, ["4 true"]);
    schema.remove().await;
}

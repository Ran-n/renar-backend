/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 10:02:07.741718
+ Revised: 	2026/12/28 10:02:07.741718
*/

//! A list of titles that is shown while others write to the same ones.

use std::time::Duration;

use renar_model_titles::Kind;
use renar_platform_database::{Database, Seen};
use renar_test_database::TestSchema;
use tokio::time::timeout;

use crate::{done, made, until_one_waits_for};

const TITLES: i32 = 300;
const LONGEST: Duration = Duration::from_mins(1);
/// One account graded every title. The numbers of the catalogues go down as those here go up, and nobody
/// saw a title for a week.
const GRADED: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now());
    INSERT INTO titles (id, media_type, tmdb_id, openlibrary_work_id, title, created_at, updated_at, last_seen_at)
        SELECT n, 'film'::mediatype, 301 - n, NULL, 'T' || n, now(), now(), now() - interval '7 days'
            FROM generate_series(1, 300) n
        UNION ALL SELECT 300 + n, 'book', NULL, 'OL' || 1301 - n || 'W', 'B' || n, now(), now(),
            now() - interval '7 days' FROM generate_series(1, 300) n;
    SELECT setval('titles_id_seq', 1000);
    INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite, rating, created_at, updated_at)
        SELECT 1, n, 'completed', 0, false, 80, now(), now() FROM generate_series(1, 600) n ORDER BY n;";

fn seen<K>(key: K) -> Seen<K> {
    Seen {
        key,
        title: "A title".to_owned(),
        year: None,
        poster_url: None,
    }
}

/// Shows both lists again and again. They are never kept, so each time their titles are due.
async fn show(database: &Database) {
    let films: Vec<_> = (1..=TITLES).map(seen).collect();
    let books = (1..=TITLES).map(|n| seen(format!("OL{}W", 1000 + n)));
    let books: Vec<_> = books.collect();
    for turn in 0..20 {
        let mut work = database.begin().await.expect("a transaction");
        let ids = work.see_screens(Kind::Film, &films).await;
        assert_eq!(ids.expect("numbers").len(), films.len(), "films, {turn}");
        drop(work);
        let mut work = database.begin().await.expect("a transaction");
        let ids = work.see_books(&books).await;
        assert_eq!(ids.expect("numbers").len(), books.len(), "books, {turn}");
    }
}

/// Takes the grades of the account out of its titles and puts them back.
async fn ban(schema: &TestSchema) {
    let mut session = schema.stay("SELECT 1").await;
    for turn in 0..20 {
        let change = "UPDATE users SET banned = NOT banned WHERE id = 1";
        assert!(session.tries(change).await, "ban {turn}");
    }
}

#[tokio::test]
async fn a_list_is_shown_while_somebody_is_banned() {
    let (schema, database) = made().await;
    schema.run(GRADED).await;
    let both = async { tokio::join!(show(&database), ban(&schema)) };
    timeout(LONGEST, both)
        .await
        .expect("neither waits for ever");
    done((schema, database)).await;
}

/// The session has title 1 and then wants 2, which the list names first.
#[tokio::test]
async fn a_list_takes_its_titles_by_number() {
    let (schema, database) = made().await;
    schema.run(GRADED).await;
    let hold = "BEGIN; SELECT FROM titles WHERE id = 1 FOR UPDATE";
    let mut holder = schema.stay(hold).await;
    let shown = async {
        let mut work = database.begin().await.expect("a transaction");
        let ids = work.see_screens(Kind::Film, &[seen(299), seen(300)]).await;
        work.commit().await.expect("it is kept");
        ids
    };
    let end = async {
        until_one_waits_for(&schema, "titles").await;
        let next = "SELECT FROM titles WHERE id = 2 FOR UPDATE NOWAIT; COMMIT";
        holder.tries(next).await
    };
    let both = async { tokio::join!(shown, end) };
    let (ids, is_free) = Box::pin(timeout(LONGEST, both)).await.expect("both end");
    assert!(is_free, "nobody has the second title yet");
    assert_eq!(ids.expect("numbers"), [(299, 2), (300, 1)].into());
    done((schema, database)).await;
}

/// What was seen today is held by nobody, so no list waits for whoever has it.
#[tokio::test]
async fn a_list_of_today_waits_for_nobody() {
    let (schema, database) = made().await;
    schema.run(GRADED).await;
    schema.run("UPDATE titles SET last_seen_at = now()").await;
    let holder = schema.stay("BEGIN; SELECT FROM titles FOR UPDATE").await;
    let mut work = database.begin().await.expect("a transaction");
    let ids = timeout(LONGEST, work.see_screens(Kind::Film, &[seen(1), seen(2)])).await;
    let ids = ids.expect("it waits for nobody").expect("numbers");
    assert_eq!(ids, [(1, 300), (2, 299)].into());
    drop((work, holder));
    done((schema, database)).await;
}

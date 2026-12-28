/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:41:29.834981
+ Revised: 	2026/12/28 04:41:29.834981
*/

//! The titles most people have, which are shown while the film catalogue is away.

use renar_model_titles::Kind;
use renar_platform_database::Database;

use crate::{done, made};

/// Films 1 to 3, of which 3 had somebody once; 4 has no number at the catalogue, and 5 is a series.
const HAD: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now() FROM generate_series(1, 3) AS n;
    INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
    SELECT n, CASE WHEN n = 5 THEN 'tv_show' ELSE 'film' END::mediatype, CASE WHEN n <> 4 THEN n END,
        'T' || n, now(), now() FROM generate_series(1, 5) AS n;
    INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    SELECT who, title, 'watching', 0, false, now(), now()
    FROM (VALUES (1, 1), (1, 2), (2, 2), (1, 3), (1, 4), (2, 4), (3, 4), (1, 5)) AS had (who, title);
    DELETE FROM media_items WHERE title_id = 3;";

async fn popular(database: &Database, most: i64) -> Vec<i32> {
    let mut work = database.begin().await.expect("a transaction");
    let titles = work.popular_titles(Kind::Film, most).await;
    let titles = titles.expect("a look").into_iter();
    titles.map(|title| title.id).collect()
}

#[tokio::test]
async fn the_titles_most_people_have_come_first() {
    let (schema, database) = made().await;
    schema.run(HAD).await;
    assert_eq!(popular(&database, 9).await, [2, 1]);
    assert_eq!(popular(&database, 1).await, [2]);
    // It reads the count that is kept, never everybody's entries.
    let kept = "UPDATE title_trackers SET trackers = 9 WHERE title_id = 1";
    schema.run(kept).await;
    assert_eq!(popular(&database, 9).await, [1, 2]);
    done((schema, database)).await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:52.211963
+ Revised: 	2026/12/28 02:00:23.752087
*/

//! Joining titles that very many have, and what titles share.

use renar_model_titles::Facts;
use renar_platform_database::Database;
use renar_test_database::TestSchema;

use crate::shared_out::{assert_right, hand_out_all};
use crate::{done, made};

/// 2,500 people with title 1, of whom each fifth has title 2 too; each graded it and one episode.
pub const BOTH: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 2500) AS n;
    INSERT INTO titles (id, media_type, title, runtime_minutes, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', 30, now(), now()), (2, 'tv_show', 'Larkhollow', 40, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, runtime_minutes, updated_at)
        VALUES (1, 1, 1, 50, now());
    INSERT INTO images (id, hash, size_bytes, created_at) VALUES (7, 'a-poster', 1, now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, rating,
        created_at, updated_at, custom_poster_image_id)
    SELECT n, n, 1, 'watching', 1, false, 80, now(), now(), CASE WHEN n = 5 THEN 7 END
    FROM generate_series(1, 2500) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, rating,
        created_at, updated_at)
    SELECT 2500 + n, n * 5, 2, 'watching', 1, false, 60, now(), now() FROM generate_series(1, 500) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at)
    SELECT id, 1, 1, 70, now() FROM media_items;";
/// What is stored of each title and what counting says.
const WRONG: &str = "SELECT id::text FROM titles WHERE (rating_sum, rating_count) <> (
        SELECT coalesce(sum(rating), 0), count(rating) FROM media_items WHERE title_id = titles.id)
    UNION ALL SELECT title_id::text FROM title_trackers WHERE trackers <> (
        SELECT count(*) FROM media_items WHERE title_id = title_trackers.title_id)
    UNION ALL SELECT title_id || ' ' || episode FROM episode_rating_aggregates AS kept
        WHERE (rating_sum, rating_count) <> (SELECT coalesce(sum(w.rating), 0), count(w.rating)
            FROM episode_watches w JOIN media_items m ON m.id = w.media_item_id
            WHERE m.title_id = kept.title_id AND w.season = kept.season AND w.episode = kept.episode)";

pub async fn assert_counted(schema: &TestSchema, when: &str) {
    assert_eq!(schema.lines(WRONG).await, [""; 0], "{when}");
    assert_right(schema, when).await;
}

/// The steps before the end. The pictures that each left behind.
async fn steps(database: &Database, pair: (i32, i32)) -> Vec<Vec<i32>> {
    let mut steps = Vec::new();
    while let Some(pictures) = database.join_step(pair.0, pair.1).await.expect("it runs") {
        steps.push(pictures);
    }
    steps
}

#[tokio::test]
async fn a_title_of_thousands_is_joined_in_steps_that_leave_everything_right() {
    let (schema, database) = made().await;
    schema.run(BOTH).await;
    assert_counted(&schema, "before").await;
    assert_eq!(database.fits_one_step(1).await, Ok(false));
    let mut pictures = vec![Vec::new(); 9];
    pictures[0].push(7);
    assert_eq!(steps(&database, (1, 2)).await, pictures);
    let left = "SELECT title_id || ' ' || count(*) FROM media_items GROUP BY title_id ORDER BY 1";
    assert_eq!(schema.lines(left).await, ["1 250", "2 2300"]);
    assert_counted(&schema, "halfway").await;
    assert_eq!(database.fits_one_step(1).await, Ok(true));
    let mut work = database.begin_giving_way().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("it is kept");
    assert_eq!(schema.lines(left).await, ["2 2500"]);
    hand_out_all(&database).await;
    assert_counted(&schema, "at the end").await;
    assert_eq!(database.join_step(1, 2).await, Ok(None), "it is gone");
    done((schema, database)).await;
}

/// Tells of a title that 60 companies made and showed, whose names end so.
async fn store(database: &Database, title: i32, (is_reversed, end): (bool, &str)) {
    let mut list: Vec<_> = (1..=60)
        .map(|id| (id, format!("Company {id}{end}")))
        .collect();
    if is_reversed {
        list.reverse();
    }
    let facts = Facts {
        networks: list.clone(),
        companies: list,
        ..Facts::default()
    };
    let mut work = database.begin().await.expect("a transaction");
    let title = work.lock_title(title).await.expect("a look").expect("it");
    work.store_facts(&title, &facts)
        .await
        .expect("it is stored");
    work.commit().await.expect("it is kept");
}

/// Two titles made by the same companies, told in another order, at once.
#[tokio::test]
async fn titles_of_the_same_companies_dont_block_each_other() {
    let (schema, database) = made().await;
    schema.run(BOTH).await;
    for end in ["", " b", " c", " d"] {
        let one = store(&database, 1, (false, end));
        tokio::join!(one, store(&database, 2, (true, end)));
    }
    let kept = "SELECT string_agg(id || name || xmin, ',' ORDER BY id)
            || (SELECT last_value FROM companies_id_seq) FROM companies";
    let before = schema.lines(kept).await;
    store(&database, 1, (true, " d")).await;
    assert_eq!(
        schema.lines(kept).await,
        before,
        "what is there is only read"
    );
    let linked = "SELECT title_id || ' ' || count(*) FROM title_networks
        GROUP BY title_id ORDER BY title_id";
    assert_eq!(schema.lines(linked).await, ["1 60", "2 60"]);
    done((schema, database)).await;
}

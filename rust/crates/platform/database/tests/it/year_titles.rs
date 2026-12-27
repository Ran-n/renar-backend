/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 17:00:52.072938
+ Revised: 	2026/12/27 23:59:23.840164
*/

//! The titles in the picture of a year's badge, through everything that moves or deletes them.

use renar_model_titles::Kind;
use renar_platform_database::TitleSpec;
use renar_test_database::TestSchema;

use crate::{done, made};

/// Two people with a badge of 2020. The first watched title 1 twice and title 2 once, the second only
/// title 1.
const WATCHED: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
        (2, 'bea', 'bea', 'bea@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, tmdb_id, poster_url, created_at, updated_at)
    VALUES (1, 'tv_show', 'Larkhollow', NULL, 'a.jpg', now(), now()),
        (2, 'tv_show', 'Larkhollow', 5, 'b.jpg', now(), now());
    SELECT setval('titles_id_seq', 100);
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    VALUES (11, 1, 1, 'watching', 2, false, now(), now()),
        (12, 1, 2, 'watching', 1, false, now(), now()),
        (21, 2, 1, 'watching', 1, false, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    VALUES (11, 1, 1, '2020-02-01Z'), (11, 1, 2, '2020-02-02Z'), (12, 1, 1, '2020-02-03Z'),
        (21, 1, 1, '2020-02-04Z');
    INSERT INTO user_badges (id, user_id, badge_code, tier, earned_at)
    VALUES (1, 1, 'year', 2020, '2021-01-01T12:00Z'), (2, 2, 'year', 2020, '2021-01-01T12:00Z'),
        (3, 1, 'finale', 1, '2021-01-01T12:00Z');";
const PICTURES: &str = "SELECT concat_ws(' ', badge_id, place, title_id) FROM user_badge_titles
    ORDER BY badge_id, place";

async fn pictured(schema: &TestSchema) -> Vec<String> {
    schema.lines(PICTURES).await
}

#[tokio::test]
async fn a_badge_given_by_hand_has_its_titles_at_once() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    assert_eq!(pictured(&schema).await, ["1 1 1", "1 2 2", "2 1 1"]);
    let mut work = database.begin().await.expect("a transaction");
    let titles = work.year_titles(1, &[2020, 2021]).await.expect("them");
    assert_eq!(titles, [(2020, 1), (2020, 2)]);
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_picture_made_again_follows_what_was_watched_since() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    let more = "INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        SELECT 12, 1, n, '2020-12-31Z' FROM generate_series(2, 5) AS n";
    schema.run(more).await;
    let mut work = database.begin().await.expect("a transaction");
    work.picture_year(1, 2020).await.expect("it is made");
    work.commit().await.expect("it is kept");
    assert_eq!(pictured(&schema).await, ["1 1 2", "1 2 1", "2 1 1"]);
    done((schema, database)).await;
}

/// The day of a grade isn't the day of a watch.
#[tokio::test]
async fn a_planned_film_with_a_grade_was_never_watched() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    let graded = "INSERT INTO titles (id, media_type, title, poster_url, created_at, updated_at)
        VALUES (3, 'film', 'The Amber Tide', 'c.jpg', now(), now());
        INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at)
        VALUES (13, 1, 3, 'want_to_watch', 0, false, now(), now());
        INSERT INTO watch_events (media_item_id, watched_at, is_initial, rating)
        VALUES (13, '2019-05-01Z', true, 80);";
    schema.run(graded).await;
    let midnight = "2020-01-01T00:00:00Z".parse().expect("a moment");
    for (status, titles) in [("want_to_watch", vec![]), ("completed", vec![(2019, 3)])] {
        let now = format!("UPDATE media_items SET status = '{status}' WHERE id = 13");
        schema.run(&now).await;
        schema
            .run(
                "DELETE FROM user_badges WHERE tier = 2019;
                INSERT INTO user_badges (id, user_id, badge_code, tier, earned_at)
                VALUES (9, 1, 'year', 2019, now())",
            )
            .await;
        let mut work = database.begin().await.expect("a transaction");
        let pictured = work.year_titles(1, &[2019]).await.expect("them");
        assert_eq!(pictured, titles, "{status}");
        let has_watched = work.watched_before(1, (midnight, 0)).await;
        assert_eq!(
            has_watched.expect("an answer"),
            !titles.is_empty(),
            "{status}"
        );
        drop(work);
    }
    done((schema, database)).await;
}

#[tokio::test]
async fn joined_titles_are_in_a_picture_once() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    let mut work = database.begin().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("it is kept");
    assert_eq!(pictured(&schema).await, ["1 2 2", "2 1 2"]);
    done((schema, database)).await;
}

/// Only the one who moves it: the other's picture stays as it was.
#[tokio::test]
async fn an_entry_moved_to_the_right_title_takes_its_picture_along() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    let mut work = database.begin().await.expect("a transaction");
    let from = work.title(1).await.expect("a look").expect("it");
    let known = TitleSpec {
        kind: Kind::Series,
        title: "Larkhollow".to_owned(),
        tmdb_id: Some(5),
        ..TitleSpec::default()
    };
    work.move_own((1, &from), &known).await.expect("it moves");
    work.commit().await.expect("it is kept");
    assert_eq!(pictured(&schema).await, ["1 2 2", "2 1 1"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_picture_goes_with_its_account() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    let mut work = database.begin().await.expect("a transaction");
    work.remove_account(1).await.expect("it goes");
    work.commit().await.expect("it is kept");
    assert_eq!(pictured(&schema).await, ["2 1 1"]);
    done((schema, database)).await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:21:26.391267
+ Revised: 	2026/12/29 17:07:28.118458
*/

//! The episodes that a catalogue lists no longer, and those that stood in for another catalogue's.

use chrono::{NaiveDate, Utc};
use renar_model_library::Cause;
use renar_platform_database::library::Eyes;
use renar_platform_database::{Database, Fill, History, Identity, NewEpisode};

use crate::shared_out::{WATCHING, assert_right, hand_out_all};
use crate::{done, made, made_at_baseline};

const TOTALS: &str = "SELECT string_agg(total_watch_minutes::text, ' ' ORDER BY id) FROM users";
const NUMBERS: &str =
    "SELECT season || 'x' || episode_number FROM episodes ORDER BY season, episode_number";
const BORROWED: &str = "SELECT title_id::text FROM borrowed_episodes ORDER BY 1";
/// The title everyone watches is `TheTVDB`'s, which has a special and a second season too.
const NUMBERED: &str = "UPDATE titles SET tvdb_id = 200;
    INSERT INTO episodes (title_id, season, episode_number, updated_at)
        VALUES (1, 0, 1, now()), (1, 2, 1, now());";

fn listed(season: i32, numbers: &[i32]) -> Vec<NewEpisode> {
    let one = |number: &i32| NewEpisode {
        season,
        number: *number,
        air_date: NaiveDate::from_ymd_opt(2020, 1, 1),
        ..NewEpisode::default()
    };
    numbers.iter().map(one).collect()
}

async fn settle_all(database: &Database) {
    while let Some(title) = database.next_unsettled(0).await.expect("a look") {
        while database.settle_step(title).await.expect("it runs") {}
    }
}

/// Everyone watched of the series what they did, and the number that their catalogue took back too.
#[tokio::test]
async fn an_episode_its_catalogue_takes_back_stays_with_whoever_watched_it() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    let mut work = database.begin().await.expect("a transaction");
    let kept = work.replace_season((1, 1), &[]).await;
    assert_eq!(kept.expect("nothing is said"), 0);
    let gone = work.replace_season((1, 1), &listed(1, &[1])).await;
    assert_eq!(gone.expect("two go"), 2);
    work.commit().await.expect("a commit");
    hand_out_all(&database).await;
    settle_all(&database).await;
    assert_eq!(schema.lines(NUMBERS).await, ["1x1"]);
    let watches = "SELECT string_agg(episodes_watched::text, ' ' ORDER BY id) || ' ' ||
        (SELECT count(*) FROM episode_watches) FROM media_items";
    assert_eq!(schema.lines(watches).await, ["1 2 3 3 0 9"]);
    // An episode without a length of its own counts with its show's.
    assert_eq!(schema.lines(TOTALS).await, ["30 60 90 90 90"]);
    assert_right(&schema, "after two went").await;
    let finished = "SELECT string_agg(status::text, ' ' ORDER BY id) FROM media_items";
    let all = "completed completed completed completed completed";
    assert_eq!(schema.lines(finished).await, [all]);
    done((schema, database)).await;
}

/// Entry 2 saw episodes 1 and 2, and now there are 1 and 3.
#[tokio::test]
async fn an_episode_that_isnt_listed_doesnt_stand_for_one_that_is_left() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    schema
        .run("UPDATE episodes SET air_date = '2020-01-01'; DELETE FROM episodes WHERE episode_number = 2;")
        .await;
    let mut work = database.begin().await.expect("a transaction");
    let counts = work
        .episode_counts((&[1, 2, 3], Eyes::Owner))
        .await
        .expect("counts");
    let left = [1, 2, 3].map(|entry| counts[&entry].left);
    assert_eq!(left, [Some(1), Some(1), Some(0)]);
    let entry = work.lock_entry(2).await.expect("a look").expect("it");
    let today = (Cause::Catalogue, Utc::now().date_naive());
    let followed = work.follow_watches(&entry, today).await;
    followed.expect("it follows");
    work.settle_entries(1).await.expect("it is noted");
    work.commit().await.expect("a commit");
    settle_all(&database).await;
    let status = "SELECT status::text FROM media_items WHERE id = 2";
    assert_eq!(schema.lines(status).await, ["watching"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn the_episodes_of_thetvdb_go_once_the_other_catalogues_are_there() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    schema.run(NUMBERED).await;
    let mut work = database.begin().await.expect("a transaction");
    let nothing = Fill::default();
    let given = work.give_number(1, Identity::Tmdb(5), &nothing).await;
    assert!(given.expect("it is free"));
    assert!(work.borrows_episodes(1).await.expect("a look"));
    let known = work.known_seasons(1, &[1, 2]).await.expect("a look");
    assert!(known.is_empty(), "they are to be asked for");
    let own = listed(1, &[1, 2, 4]);
    work.end_borrowing(1, &own).await.expect("the others go");
    work.commit().await.expect("a commit");
    assert_eq!(schema.lines(NUMBERS).await, ["1x1", "1x2", "1x4"]);
    assert!(schema.lines(BORROWED).await.is_empty());
    hand_out_all(&database).await;
    settle_all(&database).await;
    assert_right(&schema, "after the change").await;
    done((schema, database)).await;
}

/// While the list is lent, only a season that both catalogues number alike takes what its own says.
#[tokio::test]
async fn a_lent_list_never_has_a_season_of_each_catalogue() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    schema.run(NUMBERED).await;
    let mut work = database.begin().await.expect("a transaction");
    let nothing = Fill::default();
    let given = work.give_number(1, Identity::Tmdb(5), &nothing).await;
    assert!(given.expect("it is free"));
    for (season, numbers) in [(1, vec![1, 2, 3]), (2, vec![1, 2])] {
        let own = listed(season, &numbers);
        let told = work.refresh_lent_season((1, season), &own).await;
        told.expect("it is looked at");
    }
    assert_eq!(work.tried_to_end_borrowing(1).await, Ok(None));
    let now = Utc::now();
    let noted = work.note_borrowing_try(1, Some(now)).await;
    noted.expect("it is noted");
    let tried = work.tried_to_end_borrowing(1).await.expect("a look");
    assert!(tried.is_some_and(|at| (now - at).num_seconds() == 0));
    work.commit().await.expect("a commit");
    let dated = "SELECT season || 'x' || episode_number || ' ' || (air_date IS NOT NULL)
        FROM episodes ORDER BY season, episode_number";
    let as_lent = ["0x1 false", "1x1 true", "1x2 true", "1x3 true", "2x1 false"];
    assert_eq!(schema.lines(dated).await, as_lent);
    done((schema, database)).await;
}

/// A title of `TheTVDB`'s is joined to one that has the other number, with and without episodes.
#[tokio::test]
async fn a_title_that_is_joined_brings_no_second_list_of_episodes() {
    let theirs = "INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
        VALUES (2, 1, 1, '2020-01-01', now()), (2, 1, 2, '2020-01-01', now());";
    let numbered = "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at)
        VALUES (2, 'tv_show', 5, 'Larkhollow', now(), now());";
    for (more, numbers, borrowed) in [
        (theirs, vec!["1x1", "1x2"], vec![]),
        ("", vec!["0x1", "1x1", "1x2", "1x3", "2x1"], vec!["2"]),
    ] {
        let (schema, database) = made().await;
        for rows in [WATCHING, NUMBERED, numbered, more] {
            schema.run(rows).await;
        }
        let mut work = database.begin().await.expect("a transaction");
        work.merge_titles(1, 2).await.expect("they are joined");
        work.commit().await.expect("a commit");
        assert_eq!(schema.lines(NUMBERS).await, numbers);
        assert_eq!(schema.lines(BORROWED).await, borrowed);
        hand_out_all(&database).await;
        settle_all(&database).await;
        assert_right(&schema, "after they were joined").await;
        let kept = "SELECT count(*)::text FROM episode_watches";
        assert_eq!(schema.lines(kept).await, ["9"]);
        done((schema, database)).await;
    }
}

/// What the film catalogue told is kept, so a season without that came from somewhere else.
#[tokio::test]
async fn titles_numbered_before_the_change_are_found() {
    let (schema, database) = made_at_baseline().await;
    let rows =
        "INSERT INTO titles (id, media_type, tmdb_id, tvdb_id, title, created_at, updated_at)
        VALUES (1, 'tv_show', 5, 200, 'A', now(), now()), (2, 'tv_show', 6, 201, 'B', now(), now()),
            (3, 'tv_show', NULL, 202, 'C', now(), now());
        INSERT INTO episodes (title_id, season, episode_number, updated_at)
        VALUES (1, 1, 1, now()), (1, 2, 1, now()), (2, 1, 1, now()), (3, 1, 1, now());
        INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
        VALUES (1, 'season', 1, 'en', '{}', now()), (2, 'season', 1, 'en', '{}', now());";
    schema.run(rows).await;
    database.migrate(History::OURS).await.expect("all of them");
    assert_eq!(schema.lines(BORROWED).await, ["1"]);
    done((schema, database)).await;
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:08.496582
+ Revised: 	2026/12/28 08:29:15.404792
*/

//! Titles: found, made, seen and joined.

use std::time::Duration;

use crate::{done, made, until_one_waits_for};
use renar_model_titles::{Author, Closeness, Credited, Kind};
use renar_platform_database::{
    Adopts, Fill, Identity, NewEpisode, Scope, Seen, Title, TitleSpec, Work,
};

/// Two people, the first with an entry of title 1 and both with one of title 2.
const LIBRARY: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
        (2, 'bea', 'bea', 'bea@example.com', 'x', now());
    INSERT INTO images (id, hash, size_bytes, created_at) VALUES (7, 'a-poster', 1, now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at, custom_poster_image_id)
    VALUES (11, 1, 1, 'watching', 2, false, now(), now(), 7),
        (12, 1, 2, 'watching', 1, false, now(), now(), NULL),
        (22, 2, 1, 'completed', 2, false, now(), now(), NULL);
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    VALUES (11, 1, 1, now()), (11, 1, 2, now()), (12, 1, 1, now()), (22, 1, 1, now()), (22, 1, 2, now());";

fn series(name: &str) -> TitleSpec {
    TitleSpec {
        kind: Kind::Series,
        title: name.to_owned(),
        ..TitleSpec::default()
    }
}

async fn make(work: &mut Work, spec: &TitleSpec) -> Title {
    work.find_or_create_title(spec).await.expect("a title")
}

fn episode(number: i32, runtime: Option<i32>) -> NewEpisode {
    NewEpisode {
        season: 1,
        number,
        name: Some(format!("Part {number}")),
        air_date: chrono::NaiveDate::from_ymd_opt(2020, 1, 1),
        runtime,
    }
}

#[tokio::test]
async fn a_name_is_one_title_and_a_second_look_fills_what_it_lacks() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let first = make(&mut work, &series("Larkhollow")).await;
    let more = TitleSpec {
        year: Some(2019),
        runtime_minutes: Some(44),
        genres: vec!["Mystery".to_owned(), " Mystery ".to_owned()],
        ..series("  LARKHOLLOW ")
    };
    let second = make(&mut work, &more).await;
    assert_eq!((second.id, second.title.as_str()), (first.id, "Larkhollow"));
    assert_eq!(
        (second.year, second.runtime_minutes),
        (Some(2019), Some(44))
    );
    assert_eq!(work.genres(first.id).await.expect("genres"), ["Mystery"]);
    let film = TitleSpec {
        kind: Kind::Film,
        ..series("Larkhollow")
    };
    assert_ne!(make(&mut work, &film).await.id, first.id);
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_title_with_the_other_number_takes_the_one_it_turns_out_to_have() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let imported = TitleSpec {
        tvdb_id: Some(70),
        ..series("Larkhollow, as imported")
    };
    let imported = make(&mut work, &imported).await;
    let known = TitleSpec {
        tmdb_id: Some(5),
        tvdb_id: Some(70),
        ..series("Larkhollow")
    };
    let known = work.title_for((1, Adopts::Anyones), &known).await;
    let (known, pictures) = known.expect("a title");
    assert!(pictures.is_empty());
    assert_eq!(known.id, imported.id);
    assert_eq!(
        (known.tmdb_id, known.title.as_str()),
        (Some(5), "Larkhollow")
    );
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn what_an_answer_names_gets_a_number_once() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let seen = |key, title: &str, year| Seen {
        key,
        title: title.to_owned(),
        year,
        poster_url: None,
    };
    let named = [seen(5, "Larkhollow", None), seen(4, " ", None)];
    let first = work.see_screens(Kind::Series, &named).await;
    let first = first.expect("numbers");
    assert_eq!(first.keys().copied().collect::<Vec<_>>(), [5]);
    let again = [seen(5, "Another name", Some(2019))];
    let again = work.see_screens(Kind::Series, &again).await;
    assert_eq!(again.expect("numbers"), first);
    let title = work.title(first[&5]).await.expect("a look").expect("it");
    assert_eq!(
        (title.title.as_str(), title.year),
        ("Larkhollow", Some(2019))
    );
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn showing_a_known_title_uses_up_no_number() {
    let (schema, database) = made().await;
    let seen = |key| Seen {
        key,
        title: "Larkhollow".to_owned(),
        year: None,
        poster_url: None,
    };
    let mut work = database.begin().await.expect("a transaction");
    for _ in 0..3 {
        let ids = work.see_screens(Kind::Series, &[seen(5)]).await;
        assert_eq!(ids.expect("numbers"), [(5, 1)].into());
    }
    let ids = work.see_screens(Kind::Series, &[seen(5), seen(6)]).await;
    assert_eq!(ids.expect("numbers"), [(5, 1), (6, 2)].into());
    drop(work);
    done((schema, database)).await;
}

/// The answer of a catalogue that names title 5, seen `ago` before, and whether that wrote it.
async fn is_written_again(ago: &str, year: Option<i32>) -> bool {
    let (schema, database) = made().await;
    let title = format!(
        "INSERT INTO titles (id, media_type, tmdb_id, title, created_at, updated_at, last_seen_at)
        VALUES (1, 'tv_show', 5, 'Larkhollow', now(), now(), now() - interval '{ago}')"
    );
    schema.run(&title).await;
    let seen = Seen {
        key: 5,
        title: "Larkhollow".to_owned(),
        year,
        poster_url: None,
    };
    let version = "SELECT xmin::text FROM titles";
    let before = schema.lines(version).await;
    let mut work = database.begin().await.expect("a transaction");
    let ids = work.see_screens(Kind::Series, &[seen]).await;
    assert_eq!(ids.expect("numbers"), [(5, 1)].into());
    work.mark_seen(1).await.expect("it is marked");
    work.commit().await.expect("a commit");
    let after = schema.lines(version).await;
    done((schema, database)).await;
    before != after
}

#[tokio::test]
async fn a_title_seen_today_is_only_read() {
    assert!(!is_written_again("23 hours", None).await);
}

#[tokio::test]
async fn a_title_not_seen_for_a_day_is_written_again() {
    assert!(is_written_again("25 hours", None).await);
}

#[tokio::test]
async fn a_title_seen_today_still_takes_the_year_it_lacks() {
    assert!(is_written_again("1 minute", Some(2019)).await);
}

#[tokio::test]
async fn a_person_seen_today_is_written_only_when_something_changed() {
    let (schema, database) = made().await;
    let mut versions = Vec::new();
    for name in ["Ada", "Ada", "Ada B"] {
        let person = Credited {
            tmdb_id: 7,
            name: name.to_owned(),
            profile_path: None,
            character: None,
        };
        let mut work = database.begin().await.expect("a transaction");
        let ids = work.see_people(&[person]).await.expect("numbers");
        assert_eq!(ids.len(), 1);
        work.commit().await.expect("a commit");
        versions.push(schema.lines("SELECT name || xmin FROM people").await);
    }
    assert_eq!(versions[0], versions[1]);
    assert!(versions[2][0].starts_with("Ada B"));
    done((schema, database)).await;
}

#[tokio::test]
async fn joined_titles_keep_one_entry_a_person_and_the_old_number_leads_on() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let gone = make(&mut work, &series("Larkhollow")).await;
    let kept = TitleSpec {
        tmdb_id: Some(5),
        ..series("Larkhollow")
    };
    let kept = make(&mut work, &kept).await;
    assert_eq!((gone.id, kept.id), (1, 2));
    let both = [episode(1, Some(44)), episode(2, None)];
    let stored = work.store_episodes(gone.id, &both).await;
    assert_eq!(stored.expect("episodes"), 2);
    let stored = work.store_episodes(kept.id, &[episode(1, None)]).await;
    assert_eq!(stored.expect("episodes"), 1);
    work.commit().await.expect("a commit");
    schema.run(LIBRARY).await;

    let mut work = database.begin().await.expect("a transaction");
    let pictures = work.merge_titles(gone.id, kept.id).await;
    assert_eq!(pictures.expect("they are joined"), [7]);
    let found = work.resolve_title(gone.id).await.expect("a look");
    assert_eq!(found.map(|title| title.id), Some(kept.id));
    work.commit().await.expect("a commit");
    let entries = "SELECT id || ' ' || user_id || ' ' || title_id FROM media_items ORDER BY id";
    assert_eq!(schema.lines(entries).await, ["12 1 2", "22 2 2"]);
    let episodes = "SELECT title_id || ' ' || episode_number || ' ' || coalesce(runtime_minutes, 0)
        FROM episodes ORDER BY episode_number";
    assert_eq!(schema.lines(episodes).await, ["2 1 44"]);
    done((schema, database)).await;
}

/// Entry 11 alone is graded. Its episode 1 was graded once, so that has totals, of nobody.
const GRADED: &str = "DELETE FROM episode_watches WHERE media_item_id = 12;
    DELETE FROM media_items WHERE id = 12;
    UPDATE episode_watches SET rating = 80 WHERE media_item_id = 11;
    UPDATE episode_watches SET rating = NULL WHERE media_item_id = 11 AND episode = 1;";

/// The totals of a title whose grades moved away go, but not those that somebody writes to at the
/// same moment, whoever of the two is first. Entry 11 is moved, and episode 1 of entry 22 graded.
#[tokio::test]
async fn a_grade_written_while_others_move_away_is_counted() {
    let known = TitleSpec {
        tmdb_id: Some(5),
        ..series("Larkhollow")
    };
    for is_move_first in [true, false] {
        let (schema, database) = made().await;
        let mut work = database.begin().await.expect("a transaction");
        let from = make(&mut work, &series("Larkhollow")).await;
        make(&mut work, &known).await;
        work.commit().await.expect("a commit");
        schema.run(LIBRARY).await;
        schema.run(GRADED).await;

        let mut moving = database.begin().await.expect("a transaction");
        let mut grading = database.begin().await.expect("a transaction");
        let grade = (22, Scope::Episode(1, 1));
        if is_move_first {
            let moved = moving.move_own((1, &from), &known).await;
            moved.expect("it moves");
            let (graded, ()) = tokio::join!(grading.copy_grade(grade, Some(60)), async {
                until_one_waits_for(&schema, "episode_rating_aggregates").await;
                moving.commit().await.expect("a commit");
            });
            graded.expect("it is graded");
            grading.commit().await.expect("a commit");
        } else {
            let graded = grading.copy_grade(grade, Some(60)).await;
            graded.expect("it is graded");
            let moved = moving.move_own((1, &from), &known);
            let moved = tokio::time::timeout(Duration::from_secs(30), moved).await;
            moved.expect("it waits for nobody").expect("it moves");
            moving.commit().await.expect("a commit");
            grading.commit().await.expect("a commit");
        }
        let totals = "SELECT concat_ws(' ', title_id, episode, rating_sum, rating_count)
            FROM episode_rating_aggregates ORDER BY 1";
        assert_eq!(schema.lines(totals).await, ["1 1 60 1", "2 2 80 1"]);
        done((schema, database)).await;
    }
}

#[tokio::test]
async fn a_known_runtime_outlives_an_answer_without_it() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let title = make(&mut work, &series("Larkhollow")).await.id;
    for (runtime, new) in [(Some(44), 1), (None, 0)] {
        let stored = work.store_episodes(title, &[episode(1, runtime)]).await;
        assert_eq!(stored.expect("episodes"), new);
    }
    let state = work.season_state(title, 1).await.expect("a look");
    let state = state.expect("a season");
    assert_eq!((state.last, state.has_runtimes), (1, true));
    assert_eq!(work.season_state(title, 2).await.expect("a look"), None);
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn only_episodes_that_changed_are_written_again() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let title = make(&mut work, &series("Larkhollow")).await.id;
    let both = [episode(1, Some(44)), episode(2, Some(44))];
    assert_eq!(work.store_episodes(title, &both).await.expect("them"), 2);
    work.commit().await.expect("kept");
    schema
        .run("UPDATE episodes SET updated_at = '2020-01-01Z'")
        .await;
    let renamed = NewEpisode {
        name: Some("The lighthouse".to_owned()),
        ..episode(2, None)
    };
    let mut work = database.begin().await.expect("a transaction");
    let again = [episode(1, None), renamed];
    assert_eq!(work.store_episodes(title, &again).await.expect("them"), 0);
    work.commit().await.expect("kept");
    let written = "SELECT concat_ws(' ', name, runtime_minutes, updated_at > '2020-01-01Z')
        FROM episodes ORDER BY episode_number";
    assert_eq!(
        schema.lines(written).await,
        ["Part 1 44 f", "The lighthouse 44 t"]
    );
    done((schema, database)).await;
}

#[tokio::test]
async fn what_aired_on_one_day_comes_in_the_order_of_its_numbers() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let title = make(&mut work, &series("Larkhollow")).await.id;
    for number in [3, 1, 4, 2] {
        let one = [episode(number, None)];
        work.store_episodes(title, &one).await.expect("it");
    }
    let day = chrono::NaiveDate::from_ymd_opt(2021, 1, 1).expect("a day");
    let aired = work.aired_before(&[title], (day, 20)).await.expect("them");
    let numbers: Vec<_> = aired.iter().map(|one| one.episode_number).collect();
    assert_eq!(numbers, [1, 2, 3, 4]);
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn links_that_arent_named_any_more_go_only_when_the_answer_was_whole() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    let book = TitleSpec {
        kind: Kind::Book,
        work_id: Some("OL1W".to_owned()),
        title: "The Amber Tide".to_owned(),
        authors: vec![Author {
            name: "Ana  Tide".to_owned(),
            open_library_id: Some("OL1A".to_owned()),
        }],
        ..TitleSpec::default()
    };
    let book = make(&mut work, &book).await;
    assert_eq!(work.authors(book.id).await.expect("authors"), ["Ana Tide"]);
    let one = make(&mut work, &series("One")).await.id;
    let other = make(&mut work, &series("Other")).await.id;
    let mut counts = Vec::new();
    for (links, is_whole) in [
        (vec![(one, Closeness::Part)], true),
        (vec![(other, Closeness::Direct)], false),
        (vec![(other, Closeness::Direct)], true),
    ] {
        let stored = work.store_links(&book, (&links, is_whole)).await;
        assert_eq!(stored.expect("links"), Some(true));
        counts.push(work.linked_titles(&book, 1).await.expect("links").len());
    }
    assert_eq!(counts, [1, 2, 1]);
    let gone = work.store_links(&book, (&[(999, Closeness::Direct)], false));
    assert_eq!(gone.await.expect("links"), Some(false));
    let found = work.find_title(Kind::Book, Identity::Work("OL1W")).await;
    assert_eq!(found.expect("a look").map(|title| title.id), Some(book.id));
    drop(work);
    done((schema, database)).await;
}

const TOLD: &str = "INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
    SELECT id, kind, -1, 'en', jsonb_build_object('title', title), now()
    FROM titles CROSS JOIN (VALUES ('details'), ('credits')) AS kinds (kind)";
const TOLD_OF: &str = "SELECT DISTINCT title_id::text FROM tmdb_cache ORDER BY 1";

/// What a catalogue told of a number is about nothing once the title has another one, or none.
#[tokio::test]
async fn the_answers_about_a_number_go_with_it() {
    let (schema, database) = made().await;
    let mut work = database.begin().await.expect("a transaction");
    for number in [None, Some(5), Some(6), Some(7)] {
        let spec = TitleSpec {
            tmdb_id: number,
            ..series(&format!("Series {number:?}"))
        };
        make(&mut work, &spec).await;
    }
    work.commit().await.expect("a commit");
    schema.run(TOLD).await;
    let mut work = database.begin().await.expect("a transaction");
    let nothing = Fill::default();
    let given = work.give_number(1, Identity::Tmdb(4), &nothing);
    assert!(given.await.expect("it is free"));
    work.forget_number(2).await.expect("it is forgotten");
    work.merge_titles(3, 4).await.expect("they are joined");
    // The other catalogue's number says nothing of this one's.
    let given = work.give_number(4, Identity::Tvdb(9), &nothing);
    assert!(given.await.expect("it is free"));
    work.commit().await.expect("a commit");
    assert_eq!(schema.lines(TOLD_OF).await, ["4"]);
    done((schema, database)).await;
}

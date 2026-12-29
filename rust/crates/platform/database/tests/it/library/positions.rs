/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 18:13:07.553379
+ Revised: 	2026/12/29 18:33:57.253178
*/

//! Where an entry is in its series.

use chrono::Utc;
use renar_platform_database::library::{Eyes, Position};

use super::PEOPLE;
use crate::{done, made};

const AIRED: Option<i32> = Some(-1);
const TODAY: Option<i32> = Some(0);
const TO_COME: Option<i32> = Some(1);

/// An episode's season, number and the days from today to when it is shown.
type Shown = (i32, i32, Option<i32>);

/// The positions of someone at each of these places of a series with these episodes, each named
/// after its season and number.
async fn positions(episodes: &[Shown], places: &[(Option<i32>, Option<i32>)]) -> Vec<Position> {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let text =
        |number: Option<i32>| number.map_or("NULL::int".to_owned(), |number| number.to_string());
    for (id, (season, number)) in (1..).zip(places) {
        let entry = format!(
            "INSERT INTO titles (id, media_type, title, title_key, created_at, updated_at)
            VALUES ({id}, 'tv_show', 'T{id}', 't{id}', now(), now());
            INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
                current_season, current_episode, created_at, updated_at)
            VALUES ({id}, 1, {id}, 'watching', 0, false, {}, {}, now(), now());",
            text(*season),
            text(*number)
        );
        schema.run(&entry).await;
        for (season, number, day) in episodes {
            let episode = format!(
                "INSERT INTO episodes (title_id, season, episode_number, name, air_date, updated_at)
                VALUES ({id}, {season}, {number}, '{season}x{number}',
                    (now() AT TIME ZONE 'UTC')::date + {}, now())",
                text(*day)
            );
            schema.run(&episode).await;
        }
    }
    let mut work = database.begin().await.expect("a transaction");
    let ids: Vec<i32> = (1..).take(places.len()).collect();
    let entries = work.entries(1, &ids).await.expect("entries");
    let sheets = work.sheets(entries, (Eyes::Owner, Utc::now().date_naive()));
    let sheets = sheets.await.expect("sheets");
    drop(work);
    done((schema, database)).await;
    sheets.into_iter().map(|sheet| sheet.position).collect()
}

fn next(position: &Position) -> Option<(i32, i32)> {
    position.next_season.zip(position.next_episode)
}

#[tokio::test]
async fn the_next_episode_follows_the_last_one_seen() {
    let episodes = [(0, 1, AIRED), (1, 1, AIRED), (1, 2, AIRED), (2, 1, AIRED)];
    let cases = [
        ((Some(1), Some(1)), Some("1x1"), Some((1, 2))),
        ((Some(1), Some(2)), Some("1x2"), Some((2, 1))),
        ((Some(2), Some(1)), Some("2x1"), None),
        ((None, None), None, Some((1, 1))),
        ((Some(1), None), None, Some((1, 1))),
        ((Some(0), Some(1)), Some("0x1"), Some((1, 1))),
        ((Some(1), Some(9)), None, Some((2, 1))),
        ((Some(3), Some(1)), None, None),
    ];
    let found = positions(&episodes, &cases.map(|case| case.0)).await;
    for (position, (at, current, expected)) in found.iter().zip(cases) {
        assert_eq!(position.current_name.as_deref(), current, "{at:?}");
        assert_eq!(next(position), expected, "{at:?}");
        let name = expected.map(|(season, number)| format!("{season}x{number}"));
        assert_eq!(position.next_name, name, "{at:?}");
    }
}

#[tokio::test]
async fn a_season_counts_what_was_shown_up_to_the_episode_named() {
    let episodes = [
        (1, 1, AIRED),
        (1, 2, TODAY),
        (2, 1, AIRED),
        (2, 2, TO_COME),
        (2, 3, None),
        (3, 1, TO_COME),
    ];
    let cases = [
        ((1, 1), (Some(2), Some(2))),
        ((1, 2), (Some(2), Some(1))),
        ((2, 1), (Some(1), Some(2))), // the next one is still to come: counted up to it
        ((2, 2), (Some(2), Some(3))), // seen before its day
        ((2, 3), (Some(3), Some(1))),
        ((3, 1), (Some(1), None)),
        ((9, 1), (None, None)),
    ];
    let places = cases.map(|((season, number), _)| (Some(season), Some(number)));
    let found = positions(&episodes, &places).await;
    for (position, (at, expected)) in found.iter().zip(cases) {
        let totals = (position.current_total, position.next_total);
        assert_eq!(totals, expected, "{at:?}");
    }
}

#[tokio::test]
async fn episodes_numbered_through_the_series_are_counted_not_their_numbers() {
    let episodes = [(2, 11, AIRED), (2, 12, AIRED), (2, 13, TO_COME)];
    let found = positions(&episodes, &[(Some(2), Some(11))]).await;
    let totals = (found[0].current_total, found[0].next_total);
    assert_eq!(totals, (Some(2), Some(2)));
}

#[tokio::test]
async fn a_series_without_known_episodes_has_no_position() {
    let found = positions(&[], &[(Some(1), Some(1)), (None, None)]).await;
    assert_eq!(found, [Position::default(), Position::default()]);
}

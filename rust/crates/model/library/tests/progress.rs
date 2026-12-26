/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.072417
+ Revised: 	2026/12/26 19:24:45.428617
*/

//! Where someone is in a series or a book.

use chrono::NaiveDate;
use renar_model_library::{Episode, EpisodeCounts, Position, Status, finished, percent};

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 5, day).expect("a day of May")
}

fn episodes() -> Vec<Episode> {
    let episode = |(season, number)| Episode {
        season,
        number,
        name: Some(format!("{season}x{number}")),
        air_date: Some(day(1)),
    };
    [(0, 1), (1, 1), (1, 2), (2, 1)].map(episode).to_vec()
}

fn told(
    at: (Option<i32>, Option<i32>),
) -> (Option<String>, Option<usize>, Option<String>, Option<usize>) {
    let episodes = episodes();
    let position = Position::among(&episodes, at, day(10));
    let name = |episode: Option<&Episode>| episode.and_then(|one| one.name.clone());
    (
        name(position.current),
        position.current_total,
        name(position.next),
        position.next_total,
    )
}

#[test]
fn the_next_episode_follows_the_last_one_seen() {
    let name = |name: &str| Some(name.to_owned());
    assert_eq!(
        told((Some(1), Some(1))),
        (name("1x1"), Some(2), name("1x2"), Some(2))
    );
    assert_eq!(
        told((Some(1), Some(2))),
        (name("1x2"), Some(2), name("2x1"), Some(1))
    );
    assert_eq!(told((Some(2), Some(1))), (name("2x1"), Some(1), None, None));
    assert_eq!(told((None, None)), (None, None, name("0x1"), Some(1)));
    assert_eq!(
        told((Some(1), Some(9))),
        (None, Some(2), name("0x1"), Some(1))
    );
    assert_eq!(
        Position::among(&[], (Some(1), None), day(10)),
        Position::default()
    );
}

/// How many episodes the season of the last one seen has, and that of the next.
fn totals(
    episodes: &[(i32, i32, Option<NaiveDate>)],
    at: (i32, i32),
) -> (Option<usize>, Option<usize>) {
    let episode = |&(season, number, air_date)| Episode {
        season,
        number,
        name: None,
        air_date,
    };
    let episodes: Vec<Episode> = episodes.iter().map(episode).collect();
    let position = Position::among(&episodes, (Some(at.0), Some(at.1)), day(10));
    (position.current_total, position.next_total)
}

#[test]
fn a_season_counts_what_was_shown_up_to_the_episode_named() {
    let episodes = [
        (1, 1, Some(day(1))),
        (1, 2, Some(day(10))), // today
        (2, 1, Some(day(2))),
        (2, 2, Some(day(11))),
        (2, 3, None),
        (3, 1, Some(day(20))),
    ];
    for (at, counted) in [
        ((1, 1), (Some(2), Some(2))),
        ((1, 2), (Some(2), Some(1))),
        ((2, 1), (Some(1), Some(2))), // the next one is still to come: counted up to it
        ((2, 2), (Some(2), Some(3))), // seen before its day
        ((2, 3), (Some(3), Some(1))),
        ((3, 1), (Some(1), None)),
        ((9, 1), (None, Some(2))),
    ] {
        assert_eq!(totals(&episodes, at), counted, "{at:?}");
    }
    // Numbered through the series: episodes are counted, not their numbers.
    let through = [
        (2, 11, Some(day(1))),
        (2, 12, Some(day(2))),
        (2, 13, Some(day(20))),
    ];
    assert_eq!(totals(&through, (2, 11)), (Some(2), Some(2)));
}

#[test]
fn what_is_left_is_what_was_shown_and_not_seen() {
    let left = |status, watched| EpisodeCounts::of(status, 3, watched).left;
    assert_eq!(
        [-1, 0, 1, 3, 9].map(|watched| left(Status::Watching, watched)),
        [Some(3), Some(3), Some(2), Some(0), Some(0)]
    );
    assert_eq!(left(Status::Completed, 0), Some(0));
    assert_eq!(left(Status::Paused, 1), Some(2));
    assert_eq!(EpisodeCounts::of(Status::Watching, 3, 1).aired, Some(3));
    let unknown = EpisodeCounts::default();
    assert_eq!((unknown.aired, unknown.left), (None, None));
}

#[test]
fn a_finished_book_has_all_its_pages_read() {
    assert_eq!(
        [
            finished(10, Some(320)),
            finished(400, Some(320)),
            finished(3, None)
        ],
        [320, 400, 3]
    );
    assert_eq!(
        [
            percent(107, Some(320)),
            percent(400, Some(320)),
            percent(1, None)
        ],
        [Some(33), Some(100), None]
    );
}

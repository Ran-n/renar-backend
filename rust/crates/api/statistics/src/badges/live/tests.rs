/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:21:12.528193
+ Revised: 	2026/12/25 17:24:58.943144
*/

//! The live rules at their edges, on watches built in memory.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Tapped;

use super::{Tally, binge, daily_streak, finale, on_air, premiere_night};

/// The evening the episodes aired.
fn evening() -> DateTime<Utc> {
    "2026-03-02T21:00:00Z".parse().expect("a moment")
}

fn aired() -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(2026, 3, 2)
}

/// One tapped watch of an episode of season 1 of show 1, some hours after it aired.
fn seen(episode: i32, hours: i64) -> Tapped {
    Tapped {
        title_id: 1,
        season: Some(1),
        episode: Some(episode),
        at: evening() + TimeDelta::hours(hours),
        offset: None,
        air_date: aired(),
    }
}

fn film(hours: i64) -> Tapped {
    Tapped {
        season: None,
        episode: None,
        ..seen(1, hours)
    }
}

fn counts(tallies: &[Tally]) -> Vec<usize> {
    tallies.iter().map(|tally| tally.reached.len()).collect()
}

#[test]
fn on_air_is_the_air_date_or_the_day_after_on_the_watchers_clock() {
    for (hours, counted) in [(-24, false), (0, true), (24, true), (48, false)] {
        assert_eq!(!on_air(&[seen(1, hours)]).is_empty(), counted, "{hours}");
    }
    // 23:00 UTC the day after is already two days after in Madrid.
    let late = seen(1, 26);
    let abroad = Tapped {
        offset: Some(120),
        ..late
    };
    assert_eq!([on_air(&[late]).len(), on_air(&[abroad]).len()], [1, 0]);
    let undated = Tapped {
        air_date: None,
        ..late
    };
    assert!(on_air(&[undated]).is_empty());
}

#[test]
fn on_air_counts_each_episode_once_and_each_show_apart() {
    let rewatched = [seen(1, 0), seen(1, 1), seen(2, 2)];
    let tallies = on_air(&rewatched);
    assert_eq!(counts(&tallies), [2]);
    assert_eq!(tallies[0].reached[1], rewatched[2].at);
    let other = Tapped {
        title_id: 2,
        ..seen(1, 0)
    };
    assert_eq!(counts(&on_air(&[seen(1, 0), other])), [1, 1]);
}

#[test]
fn a_binge_fits_in_24_hours_and_needs_different_episodes() {
    let exact: Vec<_> = (0..5).map(|n| seen(n, i64::from(n) * 6)).collect();
    assert_eq!(counts(&binge(&exact)), [5], "the ends are 24 hours apart");
    let spread: Vec<_> = (0..5).map(|n| seen(n, i64::from(n) * 7)).collect();
    assert_eq!(counts(&binge(&spread)), [4]);
    let again: Vec<_> = (0..5).map(|n| seen(1, n)).collect();
    assert_eq!(counts(&binge(&again)), [1]);
    assert!(binge(&[film(0)]).is_empty());
}

#[test]
fn premieres_are_first_episodes_of_real_seasons() {
    let season = |number, title_id| Tapped {
        season: Some(number),
        title_id,
        ..seen(1, 0)
    };
    let later = Tapped {
        title_id: 2,
        ..seen(2, 0)
    };
    let watches = [seen(1, 0), season(2, 1), later, season(0, 3), season(1, 4)];
    assert_eq!(premiere_night(&watches).reached.len(), 2, "shows 1 and 4");
    assert!(premiere_night(&[seen(1, 48)]).reached.is_empty());
}

#[test]
fn a_finale_is_the_last_episode_seen_on_air() {
    let last = [(1, 1, 8)];
    for (watch, counted) in [(seen(8, 0), 1), (seen(7, 0), 0), (seen(8, 48), 0)] {
        assert_eq!(finale(&[watch], &last).reached.len(), counted);
    }
}

#[test]
fn the_streak_counts_days_and_a_gap_starts_again() {
    let watches: Vec<_> = [0, 1, 2, 4, 5].map(|day| seen(1, day * 24)).into();
    let firsts: Vec<_> = watches.iter().take(3).map(|watch| watch.at).collect();
    assert_eq!(daily_streak(&watches).reached, firsts);
    let same_day = [film(0), seen(1, 1), film(24)];
    assert_eq!(daily_streak(&same_day).reached.len(), 2);
}

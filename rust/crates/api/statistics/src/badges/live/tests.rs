/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:21:12.528193
+ Revised: 	2026/12/29 17:07:23.793449
*/

//! The live rules at their edges, on watches built in memory.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Viewing;

use super::{Step, Tally, basis, binge, daily_streak, finale, on_air, premiere_night};
use crate::badges::award::reached;
use crate::badges::catalog::{BINGE, Basis, Source};

/// The evening the episodes aired.
fn evening() -> DateTime<Utc> {
    "2026-03-02T21:00:00Z".parse().expect("a moment")
}

fn aired() -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(2026, 3, 2)
}

/// One tap of an episode of season 1 of show 1, some hours after it aired.
fn seen(episode: i32, hours: i64) -> Viewing {
    Viewing {
        title_id: 1,
        season: Some(1),
        episode: Some(episode),
        at: evening() + TimeDelta::hours(hours),
        offset: None,
        is_tapped: true,
        air_date: aired(),
        leaked_at: None,
        is_false_leak: false,
    }
}

fn film(hours: i64) -> Viewing {
    Viewing {
        season: None,
        episode: None,
        ..seen(1, hours)
    }
}

/// The same, brought from another service.
fn brought(watch: Viewing) -> Viewing {
    Viewing {
        is_tapped: false,
        ..watch
    }
}

fn steps(tally: &Tally) -> &[Step] {
    tally.steps(basis(Source::Any))
}

fn counts(tallies: &[Tally]) -> Vec<usize> {
    tallies.iter().map(|tally| steps(tally).len()).collect()
}

/// The most episodes within so many days.
fn within(days: i32, tallies: &[Tally]) -> Vec<usize> {
    let basis = Basis {
        days: Some(days),
        source: Source::Taps,
    };
    tallies
        .iter()
        .map(|tally| tally.steps(basis).len())
        .collect()
}

fn tiers(tally: &Tally) -> Vec<i32> {
    reached(tally).map(|award| award.tier).collect()
}

#[test]
fn on_air_is_the_air_date_or_the_day_after_on_the_watchers_clock() {
    for (hours, counted) in [(-24, false), (0, true), (24, true), (48, false)] {
        assert_eq!(!on_air(&[seen(1, hours)]).is_empty(), counted, "{hours}");
    }
    // 23:00 UTC the day after is already two days after in Madrid.
    let late = seen(1, 26);
    let abroad = Viewing {
        offset: Some(120),
        ..late
    };
    assert_eq!([on_air(&[late]).len(), on_air(&[abroad]).len()], [1, 0]);
    let undated = Viewing {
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
    assert_eq!(steps(&tallies[0])[1].at, rewatched[2].at);
    let other = Viewing {
        title_id: 2,
        ..seen(1, 0)
    };
    assert_eq!(counts(&on_air(&[seen(1, 0), other])), [1, 1]);
}

#[test]
fn a_binge_fits_in_24_hours_and_needs_different_episodes() {
    let exact: Vec<_> = (0..5).map(|n| seen(n, i64::from(n) * 6)).collect();
    assert_eq!(
        within(1, &binge(&exact)),
        [5],
        "the ends are 24 hours apart"
    );
    let spread: Vec<_> = (0..5).map(|n| seen(n, i64::from(n) * 7)).collect();
    assert_eq!(within(1, &binge(&spread)), [4]);
    let again: Vec<_> = (0..5).map(|n| seen(1, n)).collect();
    assert_eq!(within(1, &binge(&again)), [1]);
    assert!(binge(&[film(0)]).is_empty());
}

#[test]
fn premieres_are_first_episodes_of_real_seasons() {
    let season = |number, title_id| Viewing {
        season: Some(number),
        title_id,
        ..seen(1, 0)
    };
    let later = Viewing {
        title_id: 2,
        ..seen(2, 0)
    };
    let watches = [seen(1, 0), season(2, 1), later, season(0, 3), season(1, 4)];
    assert_eq!(steps(&premiere_night(&watches)).len(), 2, "shows 1 and 4");
    assert!(steps(&premiere_night(&[seen(1, 48)])).is_empty());
}

#[test]
fn a_finale_is_the_last_episode_seen_on_air() {
    let last = [(1, 1, 8)];
    for (watch, counted) in [(seen(8, 0), 1), (seen(7, 0), 0), (seen(8, 48), 0)] {
        assert_eq!(steps(&finale(&[watch], &last)).len(), counted);
    }
}

#[test]
fn the_streak_counts_days_and_a_gap_starts_again() {
    let watches: Vec<_> = [0, 1, 2, 4, 5].map(|day| seen(1, day * 24)).into();
    let firsts: Vec<_> = watches.iter().take(3).map(|watch| watch.at).collect();
    let run = daily_streak(&watches);
    let days: Vec<_> = run
        .steps(basis(Source::Taps))
        .iter()
        .map(|step| step.at)
        .collect();
    assert_eq!(days, firsts);
    let same_day = [film(0), seen(1, 1), film(24)];
    assert_eq!(daily_streak(&same_day).steps(basis(Source::Taps)).len(), 2);
}

#[test]
fn the_higher_levels_of_a_binge_go_over_more_days() {
    let steady = |many: i32| -> Vec<_> { (0..many).map(|n| seen(n, i64::from(n) * 2)).collect() };
    let tallies = binge(&steady(60));
    assert_eq!(
        [1, 3, 5].map(|days| within(days, &tallies)[0]),
        [13, 37, 60]
    );
    assert_eq!(tiers(&tallies[0]), [1, 2, 3, 4, 5, 6, 7, 8]);
    let slow: Vec<_> = (0..40).map(|n| seen(n, i64::from(n) * 3)).collect();
    // Nine in a day, 25 in three and all 40 in five: Gold was reached without Silver.
    assert_eq!(tiers(&binge(&slow)[0]), [1, 2, 3, 4, 6, 7]);
    // Exactly 30 days for 233 episodes, and one minute more.
    for (over, top) in [(0, 11), (1, 10)] {
        let mut watches: Vec<_> = (0..232).map(|n| seen(n, i64::from(n))).collect();
        let last = TimeDelta::days(30) + TimeDelta::minutes(over);
        watches.push(Viewing {
            at: evening() + last,
            ..seen(232, 0)
        });
        let best = binge(&watches)[0].best().map(|level| level.tier);
        assert_eq!(best, Some(top), "{over}");
    }
}

#[test]
fn the_days_of_a_next_level_are_counted_too() {
    let watches: Vec<_> = (0..14).map(|n| seen(n, i64::from(n))).collect();
    let tally = &binge(&watches)[0];
    assert_eq!(tally.best().map(|level| level.tier), Some(5));
    let next = BINGE.level(6).expect("Gold");
    assert_eq!(tally.steps(next.basis).len(), 14);
}

/// An import has whole shows entered at once.
#[test]
fn what_was_brought_counts_as_seen_on_air_and_for_nothing_else() {
    let watches: Vec<_> = (1..=6).map(|n| brought(seen(n, n.into()))).collect();
    assert_eq!(tiers(&on_air(&watches)[0]), [1, 2, 3, 4]);
    assert_eq!(steps(&premiere_night(&watches)).len(), 1);
    assert_eq!(steps(&finale(&watches, &[(1, 1, 6)])).len(), 1);
    assert!(binge(&watches).is_empty());
    assert!(daily_streak(&watches).steps(basis(Source::Taps)).is_empty());
}

/// 144 episodes on air, one of them brought.
#[test]
fn the_last_level_is_for_taps_alone() {
    let mut watches: Vec<_> = (1..=144).map(|n| seen(n, 0)).collect();
    assert_eq!(tiers(&on_air(&watches)[0]).last(), Some(&11));
    watches[0] = brought(watches[0]);
    assert_eq!(tiers(&on_air(&watches)[0]).last(), Some(&10));
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:17:20.573093
+ Revised: 	2026/12/29 19:45:26.965333
*/

//! The rules at their edges, on taps built in memory.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Viewing;

use super::{is_right_after_leaking, tallies};
use crate::badges::live;

fn moment(text: &str) -> DateTime<Utc> {
    text.parse().expect("a moment")
}

/// A tap of an episode that airs on the 12th and leaked on the 2nd at 08:00, so long after that.
fn tapped(episode: i32, after: TimeDelta) -> Viewing {
    let leaked = moment("2026-03-02T08:00:00Z");
    Viewing {
        title_id: 1,
        season: Some(1),
        episode: Some(episode),
        at: leaked + after,
        offset: None,
        is_tapped: true,
        air_date: NaiveDate::from_ymd_opt(2026, 3, 12),
        leaked_at: Some(leaked),
        is_false_leak: false,
    }
}

/// How far these taps got with each of the two badges.
fn reached(watches: &[Viewing]) -> [Vec<i32>; 2] {
    tallies(watches).map(|tally| super::reached(&tally).map(|award| award.tier).collect())
}

#[test]
fn a_leaked_episode_counts_until_its_day_and_is_fresh_for_24_hours() {
    let (day, second) = (TimeDelta::hours(24), TimeDelta::seconds(1));
    for (after, early, fresh) in [
        (-second, 0, 0),
        (TimeDelta::zero(), 1, 1),
        (day, 1, 1),
        (day + second, 1, 0),
        // The last second of the 11th, and the first of the 12th.
        (TimeDelta::hours(232) - second, 1, 0),
        (TimeDelta::hours(232), 0, 0),
    ] {
        let counts = reached(&[tapped(1, after)]).map(|tiers| tiers.len());
        assert_eq!(counts, [early, fresh], "{after}");
    }
}

#[test]
fn the_day_is_the_watchers() {
    let evening = tapped(1, TimeDelta::hours(231));
    let abroad = |minutes| Viewing {
        offset: Some(minutes),
        ..evening
    };
    // 23:00 on the 11th in UTC.
    let counts = [-60, 0, 59, 60].map(|minutes| reached(&[abroad(minutes)])[0].len());
    assert_eq!(counts, [1, 1, 1, 0]);
}

#[test]
fn only_a_tap_of_what_really_leaked_counts() {
    let tap = tapped(1, TimeDelta::hours(1));
    let brought = Viewing {
        is_tapped: false,
        ..tap
    };
    let closed = Viewing {
        is_false_leak: true,
        ..tap
    };
    let never = Viewing {
        leaked_at: None,
        ..tap
    };
    for watch in [brought, closed, never] {
        assert!(reached(&[watch]).iter().all(Vec::is_empty));
        assert!(!is_right_after_leaking(&watch));
        assert!(
            live::of_titles(&[watch])
                .iter()
                .all(|tally| tally.badge.code != "on_air")
        );
    }
}

#[test]
fn different_episodes_climb_the_ladder() {
    let hour = TimeDelta::hours(1);
    let twice = [tapped(1, hour), tapped(1, hour * 2)];
    assert_eq!(reached(&twice)[0], [1]);
    let mut five: Vec<Viewing> = (1..=5).map(|number| tapped(number, hour)).collect();
    five[4].title_id = 2;
    assert_eq!(reached(&five), [[1, 2, 3, 4], [1, 2, 3, 4]]);
}

/// On air, Premiere night and Finale: the 24 hours after the leak, the air day and the day after.
#[test]
fn right_after_the_leak_is_on_air_too() {
    let last = [(1, 1, 1)];
    for (hours, is_on_air) in [
        (1, true),
        (24, true),
        (25, false),
        (240, true),
        (290, false),
    ] {
        let watches = [tapped(1, TimeDelta::hours(hours))];
        let codes: Vec<&str> = live::tallies(&watches, &last)
            .iter()
            .filter(|tally| tally.counts.iter().any(|(_, steps)| !steps.is_empty()))
            .map(|tally| tally.badge.code)
            .collect();
        for code in ["on_air", "premiere_night", "finale"] {
            assert_eq!(codes.contains(&code), is_on_air, "{code} {hours}");
        }
        let is_early = hours < 232;
        assert_eq!(
            live::counts_for_many_shows(&watches, &[]),
            is_on_air || is_early
        );
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 18:05:58.680820
+ Revised: 	2026/12/29 18:05:58.680820
*/

//! The day of a streak's level, when a watch is dated ahead of one that comes after it.

use chrono::{DateTime, TimeDelta, Utc};
use renar_platform_database::statistics::{Streak, Viewing};

use super::super::streak_after;
use crate::badges::catalog::streak_milestones;

const fn tap(at: DateTime<Utc>) -> Viewing {
    Viewing {
        title_id: 1,
        season: Some(1),
        episode: Some(1),
        at,
        offset: None,
        is_tapped: true,
        air_date: None,
        leaked_at: None,
        is_false_leak: false,
    }
}

/// The first of the day gives the level, though a later one was looked at before it.
#[test]
fn an_earlier_tap_of_the_same_day_dates_the_level() {
    let days = streak_milestones().next().expect("a level");
    let early: DateTime<Utc> = "2026-01-10T00:16:00Z".parse().expect("a moment");
    let stored = Streak {
        last_day: early.date_naive(),
        run_days: days,
        longest: days,
    };
    let taps = [tap(early), tap(early + TimeDelta::hours(1))];
    let (after, awards) = streak_after(stored, &taps).expect("it goes on");
    assert_eq!(after, stored);
    let dated: Vec<_> = awards.iter().map(|one| (one.tier, one.earned_at)).collect();
    assert_eq!(dated, [(days, early)]);
}

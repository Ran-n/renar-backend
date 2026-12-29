/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.190039
+ Revised: 	2026/12/29 17:07:23.620368
*/

//! When a show is complete, on watches and episodes built in memory.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::{ShownEpisode, Viewing};

use super::{ALWAYS, NEVER, until};
use crate::badges::catalog::{BINGE, Badge, ON_AIR};

fn first() -> DateTime<Utc> {
    "2026-03-02T21:00:00Z".parse().expect("a moment")
}

/// One a week, so many of them.
fn weekly(many: i32) -> Vec<ShownEpisode> {
    let one = |number: i32| ShownEpisode {
        title_id: 1,
        season: 1,
        number,
        air_date: day(number),
    };
    (1..=many).map(one).collect()
}

fn day(number: i32) -> NaiveDate {
    (first() + TimeDelta::weeks(i64::from(number) - 1)).date_naive()
}

fn tapped(number: i32, at: DateTime<Utc>) -> Viewing {
    Viewing {
        title_id: 1,
        season: Some(1),
        episode: Some(number),
        at,
        offset: None,
        is_tapped: true,
        air_date: Some(day(number)),
        leaked_at: None,
        is_false_leak: false,
    }
}

/// On the evening it aired.
fn live(number: i32) -> Viewing {
    tapped(number, first() + TimeDelta::weeks(i64::from(number) - 1))
}

fn ends(badge: &Badge, (watches, episodes): (&[Viewing], i32), today: NaiveDate) -> NaiveDate {
    let seen: Vec<&Viewing> = watches.iter().collect();
    let top = badge.top_for(episodes);
    until((badge, top), (&seen, &weekly(episodes)), today).day
}

#[test]
fn a_show_seen_on_air_is_complete_until_one_is_missing() {
    let all: Vec<_> = (1..=7).map(live).collect();
    let today = day(20);
    assert_eq!(ends(&ON_AIR, (&all, 7), today), ALWAYS);
    assert_eq!(ends(&ON_AIR, (&all[..5], 7), today), day(6));
    assert_eq!(ends(&ON_AIR, (&all[1..], 7), today), NEVER, "not the first");
    // The one that is listed already and still to come.
    assert_eq!(ends(&ON_AIR, (&all[..5], 7), day(5)), day(6));
    let mut late = all;
    late[3].at += TimeDelta::days(3);
    assert_eq!(ends(&ON_AIR, (&late, 7), today), day(4));
}

#[test]
fn the_watch_that_completes_it_is_the_last_of_those_aired() {
    let watches: Vec<_> = (1..=7).map(live).collect();
    let seen: Vec<&Viewing> = watches.iter().collect();
    let found = until((&ON_AIR, 4), (&seen, &weekly(7)), day(5));
    assert_eq!(found.by.map(|step| step.at), Some(watches[4].at));
}

#[test]
fn a_binge_is_complete_when_one_window_has_every_episode() {
    let at = |hours: i64| first() + TimeDelta::weeks(60) + TimeDelta::hours(hours);
    let one_go: Vec<_> = (1..=10).map(|n| tapped(n, at(n.into()))).collect();
    let today = day(80);
    assert_eq!(ends(&BINGE, (&one_go, 10), today), ALWAYS);
    assert_eq!(ends(&BINGE, (&one_go, 11), today), day(11));
    // All of them, but the first on another day.
    let mut two_goes = one_go;
    two_goes[9].at += TimeDelta::days(4);
    assert_eq!(ends(&BINGE, (&two_goes, 10), today), day(10));
    // The second time counts, in whatever order.
    let again = (1..=10).rev().map(|n| tapped(n, at(500 - i64::from(n))));
    two_goes.extend(again);
    assert_eq!(ends(&BINGE, (&two_goes, 10), today), ALWAYS);
}

#[test]
fn nothing_is_complete_without_episodes_that_have_a_day() {
    assert_eq!(ends(&ON_AIR, (&[live(1)], 0), day(20)), NEVER);
    assert_eq!(ends(&BINGE, (&[], 5), day(20)), NEVER);
}

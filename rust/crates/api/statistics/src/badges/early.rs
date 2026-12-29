/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:16:45.282424
+ Revised: 	2026/12/29 19:45:26.931721
*/

//! What watching an episode that got out before its air date counts for: two badges of their own, and
//! as seen on air right after it did. Only taps count, from the moment Renar opened the leak: nobody can
//! have marked it here before.
//!
//! A leak that was closed counts for nothing, and takes back what was given for it alone.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::{OnShelf, Viewing};
use renar_platform_database::{Failure, Work};

use super::award::{Award, ENDED, Key, reached, window};
use super::catalog::{Badge, FRESH_FROM_THE_FUTURE, TIME_TRAVELLER, by_code};
use super::live::{self, Tally, episode, first_steps, local_day, of_source, tally};

/// How long after it was opened a leak is fresh, to the second.
const FRESH: TimeDelta = TimeDelta::hours(24);

/// When the episode leaked, if that was before this tap and wasn't a mistake.
fn leaked(watch: &Viewing) -> Option<DateTime<Utc>> {
    let leaked = watch.leaked_at.filter(|leaked| *leaked <= watch.at);
    leaked.filter(|_| watch.is_tapped && !watch.is_false_leak)
}

/// Whether it was tapped within 24 hours of the leak.
pub fn is_right_after_leaking(watch: &Viewing) -> bool {
    leaked(watch).is_some_and(|leaked| watch.at - leaked <= FRESH)
}

/// Whether it was tapped before the day it aired, by the watcher's own clock.
fn is_before_airing(watch: &Viewing) -> bool {
    let is_before = watch.air_date.is_some_and(|day| local_day(watch) < day);
    is_before && leaked(watch).is_some()
}

/// The distinct episodes among some watches, of all shows together.
fn episodes(badge: &'static Badge, watches: &[&Viewing]) -> Tally {
    tally((badge, None), |source| {
        first_steps(of_source(watches, source), |watch| {
            (watch.title_id, episode(watch))
        })
    })
}

/// The tallies of the two badges for it.
pub fn tallies(watches: &[Viewing]) -> [Tally; 2] {
    let early: Vec<&Viewing> = watches.iter().filter(|one| is_before_airing(one)).collect();
    let fresh = early.iter().copied();
    let fresh: Vec<&Viewing> = fresh.filter(|one| is_right_after_leaking(one)).collect();
    [
        episodes(&TIME_TRAVELLER, &early),
        episodes(&FRESH_FROM_THE_FUTURE, &fresh),
    ]
}

/// Whether its episode hasn't aired by the official dates. One without a day got out before it had one.
fn is_unaired(watch: &Viewing, today: NaiveDate) -> bool {
    watch
        .air_date
        .map_or(watch.leaked_at.is_some(), |day| day > today)
}

/// Takes the levels about a show off a shelf that only watches of what hasn't aired are enough for, for
/// somebody else than its owner. One that the other watches are enough for later on has the day of those. What
/// was there before there can have been such a watch has nothing to do with it.
pub async fn hide(
    work: &mut Work,
    (user, shelf): (i32, &mut Vec<OnShelf>),
    now: DateTime<Utc>,
) -> Result<(), Failure> {
    let titles: Vec<i32> = shelf.iter().filter_map(|one| one.title_id).collect();
    let early = work.first_early((user, &titles)).await?;
    let early: HashMap<i32, DateTime<Utc>> = early.into_iter().collect();
    if early.is_empty() {
        return Ok(());
    }
    let titles: Vec<i32> = early.keys().copied().collect();
    let mut watches = work.viewings_of((user, &titles), window(now)).await?;
    watches.retain(|watch| !is_unaired(watch, now.date_naive()));
    let tallies = live::of_titles(&watches);
    let levels = tallies.iter().flat_map(reached);
    let levels: HashMap<Key, DateTime<Utc>> =
        levels.map(|one| (one.key(), one.earned_at)).collect();
    shelf.retain_mut(|one| {
        let since = one.title_id.and_then(|title| early.get(&title));
        if since.is_none_or(|since| one.earned_at < *since) {
            return true;
        }
        let badge = by_code(&one.code).map_or("", |badge| badge.code);
        let known = levels.get(&(badge, one.title_id, one.tier));
        one.earned_at = known.map_or(one.earned_at, |at| one.earned_at.max(*at));
        known.is_some()
    });
    shelf.sort_by_key(|one| Reverse((one.earned_at, one.id)));
    Ok(())
}

/// The levels that these watches would be enough for if the leaks that were closed had been real, and
/// aren't: those that were given for them alone. `earned` is what they are enough for.
pub async fn given_for_nothing(
    work: &mut Work,
    watches: &[Viewing],
    earned: &[Award],
) -> Result<Vec<Key>, Failure> {
    if !watches.iter().any(|one| one.is_tapped && one.is_false_leak) {
        return Ok(Vec::new());
    }
    let as_if_real = |watch: &Viewing| Viewing {
        is_false_leak: false,
        ..*watch
    };
    let watches: Vec<Viewing> = watches.iter().map(as_if_real).collect();
    let finales = work
        .last_episodes(&live::seen_on_air(&watches), &ENDED)
        .await?;
    let earned: HashSet<Key> = earned.iter().map(Award::key).collect();
    let tallies = live::tallies(&watches, &finales);
    let levels = tallies.iter().flat_map(reached).map(|award| award.key());
    Ok(levels.filter(|level| !earned.contains(level)).collect())
}

#[cfg(test)]
mod tests;

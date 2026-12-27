/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.642492
+ Revised: 	2026/12/27 18:04:51.547366
*/

//! The rules of the live badges. Each turns someone's tapped watches into tallies: for a badge and
//! its subject, the moment each further step was reached. A tally gives both the tiers earned with
//! their dates and how close the next one is. Nothing here reads anything.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Tapped;

use super::catalog::{BINGE, Badge, DAILY_STREAK, FINALE, ON_AIR, PREMIERE_NIGHT};
use crate::streak::run_lengths;

const BINGE_HOURS: i64 = 24;
/// A show that airs in the evening in America is seen in Europe the next day.
const DAYS_ON_AIR: i64 = 1;

/// How far someone got with a badge: `reached[n - 1]` is when the count first got to `n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tally {
    /// Which badge.
    pub badge: &'static Badge,
    /// The title it is about.
    pub title_id: Option<i32>,
    /// The moments, oldest first.
    pub reached: Vec<DateTime<Utc>>,
}

fn tally(badge: &'static Badge, title_id: Option<i32>, reached: Vec<DateTime<Utc>>) -> Tally {
    Tally {
        badge,
        title_id,
        reached,
    }
}

/// The day of a watch on the watcher's own clock; UTC when the app sent none.
pub fn local_day(watch: &Tapped) -> NaiveDate {
    streak_day(watch.at, watch.offset)
}

/// The same for a moment and its clock: the day it counts for in the streak.
pub fn streak_day(at: DateTime<Utc>, offset: Option<i16>) -> NaiveDate {
    (at + TimeDelta::minutes(offset.unwrap_or_default().into())).date_naive()
}

fn is_near_airing(watch: &Tapped) -> bool {
    let after = |aired: NaiveDate| (local_day(watch) - aired).num_days();
    watch
        .air_date
        .is_some_and(|aired| (0..=DAYS_ON_AIR).contains(&after(aired)))
}

/// When each distinct key was first seen. The watches come oldest first.
fn first_moments<'a, K: Eq + Hash>(
    watches: impl IntoIterator<Item = &'a Tapped>,
    key: impl Fn(&Tapped) -> K,
) -> Vec<DateTime<Utc>> {
    let mut seen = HashSet::new();
    let new = watches.into_iter().filter(|watch| seen.insert(key(watch)));
    new.map(|watch| watch.at).collect()
}

type Show<'a> = (i32, Vec<&'a Tapped>);

/// The episodes watched of each show, the shows in the order first watched.
fn by_show<'a>(watches: impl IntoIterator<Item = &'a Tapped>) -> Vec<Show<'a>> {
    let mut places: HashMap<i32, usize> = HashMap::new();
    let mut shows: Vec<Show<'a>> = Vec::new();
    for watch in watches.into_iter().filter(|watch| watch.episode.is_some()) {
        let place = *places.entry(watch.title_id).or_insert_with(|| {
            shows.push((watch.title_id, Vec::new()));
            shows.len() - 1
        });
        shows[place].1.push(watch);
    }
    shows
}

fn episode(watch: &Tapped) -> (Option<i32>, Option<i32>) {
    (watch.season, watch.episode)
}

/// Per show: its episodes seen within a day of airing.
fn on_air(watches: &[Tapped]) -> Vec<Tally> {
    let live = by_show(watches.iter().filter(|watch| is_near_airing(watch)));
    let one = |(title, seen): Show<'_>| tally(&ON_AIR, Some(title), first_moments(seen, episode));
    live.into_iter().map(one).collect()
}

/// The watches of the last hours, with how often each episode is among them: every watch enters
/// and leaves once, however many are inside.
#[derive(Default)]
struct Window<'a> {
    watches: VecDeque<&'a Tapped>,
    times: HashMap<(Option<i32>, Option<i32>), usize>,
}

impl<'a> Window<'a> {
    fn add(&mut self, watch: &'a Tapped) {
        *self.times.entry(episode(watch)).or_default() += 1;
        self.watches.push_back(watch);
        let is_past = |first: &mut &Tapped| watch.at - first.at > TimeDelta::hours(BINGE_HOURS);
        while let Some(gone) = self.watches.pop_front_if(is_past) {
            let left = self.times.entry(episode(gone)).or_default();
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.times.remove(&episode(gone));
            }
        }
    }
}

/// The most episodes of one show seen inside any 24 hours.
fn binge_steps(seen: &[&Tapped]) -> Vec<DateTime<Utc>> {
    let mut window = Window::default();
    let mut steps = Vec::new();
    for watch in seen {
        window.add(watch);
        if window.times.len() > steps.len() {
            steps.push(watch.at);
        }
    }
    steps
}

fn binge(watches: &[Tapped]) -> Vec<Tally> {
    let shows = by_show(watches).into_iter();
    let one = |(title, seen): Show<'_>| tally(&BINGE, Some(title), binge_steps(&seen));
    shows.map(one).collect()
}

/// The shows with a season's first episode seen within a day of airing. Season 0 holds the
/// specials, which have no premiere.
fn premiere_night(watches: &[Tapped]) -> Tally {
    let premieres = watches.iter().filter(|watch| {
        watch.episode == Some(1)
            && watch.season.is_some_and(|season| season != 0)
            && is_near_airing(watch)
    });
    let reached = first_moments(premieres, |watch| watch.title_id);
    tally(&PREMIERE_NIGHT, None, reached)
}

/// The ended shows whose last episode was seen within a day of airing.
fn finale(watches: &[Tapped], last: &[(i32, i32, i32)]) -> Tally {
    let last: HashSet<_> = last.iter().copied().collect();
    let finales = watches.iter().filter(|watch| {
        let place = watch.season.zip(watch.episode);
        let is_last =
            place.is_some_and(|(season, number)| last.contains(&(watch.title_id, season, number)));
        is_last && is_near_airing(watch)
    });
    let reached = first_moments(finales, |watch| watch.title_id);
    tally(&FINALE, None, reached)
}

/// The longest run of local days with a watch, by the first watch of each day.
fn daily_streak(watches: &[Tapped]) -> Tally {
    let mut first_of_day: HashMap<NaiveDate, DateTime<Utc>> = HashMap::new();
    for watch in watches {
        first_of_day.entry(local_day(watch)).or_insert(watch.at);
    }
    let mut steps = Vec::new();
    for (day, length) in run_lengths(first_of_day.keys().copied()) {
        if usize::try_from(length).is_ok_and(|length| length > steps.len()) {
            steps.extend(first_of_day.get(&day));
        }
    }
    tally(&DAILY_STREAK, None, steps)
}

/// The shows that could have a finale among these watches.
pub fn seen_on_air(watches: &[Tapped]) -> Vec<i32> {
    let live = watches.iter().filter(|watch| is_near_airing(watch));
    let titles: HashSet<i32> = live.map(|watch| watch.title_id).collect();
    titles.into_iter().collect()
}

/// The tallies of the badges about a title, which only the watches of that title count for.
pub fn of_titles(watches: &[Tapped]) -> Vec<Tally> {
    let mut tallies = on_air(watches);
    tallies.extend(binge(watches));
    tallies
}

/// Whether any of these watches counts for a badge about many shows, a premiere or a finale.
/// `last` is as in [`tallies`].
pub fn has_premiere_or_finale(watches: &[Tapped], last: &[(i32, i32, i32)]) -> bool {
    let tallies = [premiere_night(watches), finale(watches, last)];
    tallies.iter().any(|tally| !tally.reached.is_empty())
}

/// Every live badge's tallies for one account's watches, oldest first. `last` is the last episode
/// of each ended show among [`seen_on_air`].
pub fn tallies(watches: &[Tapped], last: &[(i32, i32, i32)]) -> Vec<Tally> {
    let mut tallies = of_titles(watches);
    tallies.push(premiere_night(watches));
    tallies.push(finale(watches, last));
    tallies.push(daily_streak(watches));
    tallies
}

#[cfg(test)]
mod tests;

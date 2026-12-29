/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.642492
+ Revised: 	2026/12/29 17:07:23.699637
*/

//! The rules of the live badges. Each turns someone's watches into tallies: for a badge and its
//! subject, the moment each further step was reached. A tally gives both the levels earned with
//! their dates and how close the next one is. Nothing here reads anything.
//!
//! What was brought from another service counts for what is seen on air (On air, Premiere night,
//! Finale). Only taps count for a binge and a streak: an import often has whole shows entered at once.
//! An episode that leaked is also seen on air right after it did; the badges for that alone are in
//! [`early`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Viewing;

use super::catalog::{
    BINGE, Badge, Basis, DAILY_STREAK, FINALE, Level, ON_AIR, PREMIERE_NIGHT, Source,
};
use super::early;
use crate::streak::run_lengths;

/// A show that airs in the evening in America is seen in Europe the next day.
const DAYS_ON_AIR: i64 = 1;

/// When a count got one higher, and by what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// When.
    pub at: DateTime<Utc>,
    /// Whether that watch was tapped in Renar.
    pub is_tapped: bool,
}

/// How far someone got with a badge, by each of the counts that its levels go by: the n-th step is
/// when that count first got to n.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tally {
    /// Which badge.
    pub badge: &'static Badge,
    /// The title it is about.
    pub title_id: Option<i32>,
    /// The steps, oldest first.
    pub counts: Vec<(Basis, Vec<Step>)>,
}

impl Tally {
    /// The steps of one count.
    pub fn steps(&self, basis: Basis) -> &[Step] {
        let own = self.counts.iter().find(|(own, _)| *own == basis);
        own.map_or(&[], |(_, steps)| steps)
    }

    /// The step that reached a level.
    pub fn reached(&self, level: &Level) -> Option<Step> {
        let place = usize::try_from(level.needed.checked_sub(1)?).ok()?;
        self.steps(level.basis).get(place).copied()
    }

    /// The highest level reached. One within more days can be reached without the one before it.
    pub fn best(&self) -> Option<Level> {
        let levels = self.badge.levels().take(self.badge.thresholds.len());
        levels.filter(|level| self.reached(level).is_some()).last()
    }
}

const fn basis(source: Source) -> Basis {
    Basis { days: None, source }
}

/// The tally of a badge for everything that was watched, and for the taps alone.
pub(super) fn tally(
    (badge, title_id): (&'static Badge, Option<i32>),
    count: impl Fn(Source) -> Vec<Step>,
) -> Tally {
    Tally {
        badge,
        title_id,
        counts: [Source::Any, Source::Taps]
            .map(|source| (basis(source), count(source)))
            .into(),
    }
}

/// The day of a watch on the watcher's own clock; UTC when the app sent none.
pub fn local_day(watch: &Viewing) -> NaiveDate {
    streak_day(watch.at, watch.offset)
}

/// The same for a moment and its clock: the day it counts for in the streak.
pub fn streak_day(at: DateTime<Utc>, offset: Option<i16>) -> NaiveDate {
    (at + TimeDelta::minutes(offset.unwrap_or_default().into())).date_naive()
}

/// Whether it was watched as the episode aired, or as it leaked.
fn is_near_airing(watch: &Viewing) -> bool {
    let after = |aired: NaiveDate| (local_day(watch) - aired).num_days();
    let is_on_air = watch
        .air_date
        .is_some_and(|aired| (0..=DAYS_ON_AIR).contains(&after(aired)));
    is_on_air || early::is_right_after_leaking(watch)
}

/// When each distinct key was first seen. The watches come oldest first.
pub(super) fn first_steps<'a, K: Eq + Hash>(
    watches: impl IntoIterator<Item = &'a Viewing>,
    key: impl Fn(&Viewing) -> K,
) -> Vec<Step> {
    let mut seen = HashSet::new();
    let new = watches.into_iter().filter(|watch| seen.insert(key(watch)));
    new.map(step).collect()
}

const fn step(watch: &Viewing) -> Step {
    Step {
        at: watch.at,
        is_tapped: watch.is_tapped,
    }
}

/// All of them, or the taps alone.
pub(super) fn of_source<'a>(
    watches: &[&'a Viewing],
    source: Source,
) -> impl Iterator<Item = &'a Viewing> {
    let counts = move |watch: &&Viewing| watch.is_tapped || source == Source::Any;
    watches.iter().copied().filter(counts)
}

/// Those that were tapped in Renar.
pub fn taps(watches: &[Viewing]) -> impl Iterator<Item = &Viewing> {
    watches.iter().filter(|watch| watch.is_tapped)
}

type Show<'a> = (i32, Vec<&'a Viewing>);

/// The episodes watched of each show, the shows in the order first watched.
fn by_show<'a>(watches: impl IntoIterator<Item = &'a Viewing>) -> Vec<Show<'a>> {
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

/// Its season and number.
pub type Place = (Option<i32>, Option<i32>);

pub(super) const fn episode(watch: &Viewing) -> Place {
    (watch.season, watch.episode)
}

/// Per show: its episodes seen within a day of airing.
fn on_air(watches: &[Viewing]) -> Vec<Tally> {
    let live = by_show(watches.iter().filter(|watch| is_near_airing(watch)));
    let one = |(title, seen): Show<'_>| {
        tally((&ON_AIR, Some(title)), |source| {
            first_steps(of_source(&seen, source), episode)
        })
    };
    live.into_iter().map(one).collect()
}

/// When each episode was first seen within a day of airing.
pub fn seen_near_airing(watches: &[&Viewing]) -> HashMap<Place, Step> {
    let mut first = HashMap::new();
    for watch in watches.iter().filter(|watch| is_near_airing(watch)) {
        first.entry(episode(watch)).or_insert_with(|| step(watch));
    }
    first
}

/// The watches of the last days, with how often each episode is among them: every watch enters
/// and leaves once, however many are inside.
struct Window<'a> {
    length: TimeDelta,
    watches: VecDeque<&'a Viewing>,
    times: HashMap<Place, usize>,
}

impl<'a> Window<'a> {
    fn of(days: i32) -> Self {
        Self {
            length: TimeDelta::days(days.into()),
            watches: VecDeque::new(),
            times: HashMap::new(),
        }
    }

    fn add(&mut self, watch: &'a Viewing) {
        *self.times.entry(episode(watch)).or_default() += 1;
        self.watches.push_back(watch);
        let length = self.length;
        let is_past = |first: &mut &Viewing| watch.at - first.at > length;
        while let Some(gone) = self.watches.pop_front_if(is_past) {
            let left = self.times.entry(episode(gone)).or_default();
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.times.remove(&episode(gone));
            }
        }
    }
}

/// The most episodes of one show tapped inside so many days, each 24 hours long. `counts` leaves
/// some out.
pub fn binge_steps(seen: &[&Viewing], days: i32, counts: impl Fn(Place) -> bool) -> Vec<Step> {
    let mut window = Window::of(days);
    let mut steps = Vec::new();
    for watch in of_source(seen, Source::Taps).filter(|watch| counts(episode(watch))) {
        window.add(watch);
        if window.times.len() > steps.len() {
            steps.push(step(watch));
        }
    }
    steps
}

/// The counts of one show: within the days of each level that its episodes could reach, and of the
/// one after, which shows how far that is.
fn binge_of((title, seen): &Show<'_>) -> Tally {
    let episodes: HashSet<_> = of_source(seen, Source::Taps).map(episode).collect();
    let mut counts: Vec<(Basis, Vec<Step>)> = Vec::new();
    for level in BINGE.levels() {
        let is_new = counts.iter().all(|(basis, _)| *basis != level.basis);
        if let Some(days) = level.basis.days.filter(|_| is_new) {
            counts.push((level.basis, binge_steps(seen, days, |_| true)));
        }
        if usize::try_from(level.needed).is_ok_and(|needed| needed > episodes.len()) {
            break;
        }
    }
    Tally {
        badge: &BINGE,
        title_id: Some(*title),
        counts,
    }
}

fn binge(watches: &[Viewing]) -> Vec<Tally> {
    by_show(taps(watches)).iter().map(binge_of).collect()
}

/// The shows with a season's first episode seen within a day of airing. Season 0 holds the
/// specials, which have no premiere.
fn premiere_night(watches: &[Viewing]) -> Tally {
    let premieres = watches.iter().filter(|watch| {
        watch.episode == Some(1)
            && watch.season.is_some_and(|season| season != 0)
            && is_near_airing(watch)
    });
    let premieres: Vec<_> = premieres.collect();
    tally((&PREMIERE_NIGHT, None), |source| {
        first_steps(of_source(&premieres, source), |watch| watch.title_id)
    })
}

/// The ended shows whose last episode was seen within a day of airing.
fn finale(watches: &[Viewing], last: &[(i32, i32, i32)]) -> Tally {
    let last: HashSet<_> = last.iter().copied().collect();
    let finales = watches.iter().filter(|watch| {
        let place = watch.season.zip(watch.episode);
        let is_last =
            place.is_some_and(|(season, number)| last.contains(&(watch.title_id, season, number)));
        is_last && is_near_airing(watch)
    });
    let finales: Vec<_> = finales.collect();
    tally((&FINALE, None), |source| {
        first_steps(of_source(&finales, source), |watch| watch.title_id)
    })
}

/// The longest run of local days with a tap, by the first one of each day.
fn daily_streak(watches: &[Viewing]) -> Tally {
    let mut first_of_day: HashMap<NaiveDate, Step> = HashMap::new();
    for watch in taps(watches) {
        first_of_day
            .entry(local_day(watch))
            .or_insert_with(|| step(watch));
    }
    let mut steps = Vec::new();
    for (day, length) in run_lengths(first_of_day.keys().copied()) {
        if usize::try_from(length).is_ok_and(|length| length > steps.len()) {
            steps.extend(first_of_day.get(&day));
        }
    }
    Tally {
        badge: &DAILY_STREAK,
        title_id: None,
        counts: vec![(basis(Source::Taps), steps)],
    }
}

/// The shows that could have a finale among these watches.
pub fn seen_on_air(watches: &[Viewing]) -> Vec<i32> {
    let live = watches.iter().filter(|watch| is_near_airing(watch));
    let titles: HashSet<i32> = live.map(|watch| watch.title_id).collect();
    titles.into_iter().collect()
}

/// The tallies of the badges about a title, which only the watches of that title count for.
pub fn of_titles(watches: &[Viewing]) -> Vec<Tally> {
    let mut tallies = on_air(watches);
    tallies.extend(binge(watches));
    tallies
}

/// Whether any of these watches counts for a badge about many shows: a premiere, a finale, or an
/// episode that leaked. `last` is as in [`tallies`].
pub fn counts_for_many_shows(watches: &[Viewing], last: &[(i32, i32, i32)]) -> bool {
    let tallies = [premiere_night(watches), finale(watches, last)];
    let mut tallies = tallies.into_iter().chain(early::tallies(watches));
    tallies.any(|tally| !tally.steps(basis(Source::Any)).is_empty())
}

/// Every live badge's tallies for one account's watches, oldest first. `last` is the last episode
/// of each ended show among [`seen_on_air`].
pub fn tallies(watches: &[Viewing], last: &[(i32, i32, i32)]) -> Vec<Tally> {
    let mut tallies = of_titles(watches);
    tallies.push(premiere_night(watches));
    tallies.push(finale(watches, last));
    tallies.extend(early::tallies(watches));
    tallies.push(daily_streak(watches));
    tallies
}

#[cfg(test)]
mod tests;

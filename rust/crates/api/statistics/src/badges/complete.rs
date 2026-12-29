/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.115937
+ Revised: 	2026/12/29 15:33:59.751305
*/

//! How far a badge about a show can go, and whether its owner has all that the show allows.
//!
//! A show has only so many episodes, so its badges end at some level: its top. Who holds that level
//! and has every episode aired so far has it complete. That is kept as the day it ends by itself,
//! the first one with an episode that is missing, so that nothing has to be written when one airs.
//! When the show's episodes changed since, it is worked out again for whoever asks.
//!
//! A show long enough for the secret level is complete at the one below it as well: to whoever
//! doesn't know of the last, that one is the top.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::{
    Completion, EpisodeCount, OnShelf, ShownEpisode, Viewing,
};
use renar_platform_database::{Failure, Work};

use super::award::window;
use super::catalog::{Badge, LAST_KNOWN, by_code};
use super::live::{Place, Step, binge_steps, seen_near_airing};

/// The badge of a show.
pub type About = (&'static str, i32);

/// No day is before it: something of the first day is missing already.
const NEVER: NaiveDate = NaiveDate::from_ymd_opt(1, 1, 1).expect("a day");
/// Nothing is missing. The last day that everything in between can write.
const ALWAYS: NaiveDate = NaiveDate::from_ymd_opt(9999, 12, 31).expect("a day");

/// Up to when somebody has all of a show, and the watch that made it so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Until {
    /// Complete on every day before this one.
    day: NaiveDate,
    /// The watch that brought the last of the episodes aired so far.
    by: Option<Step>,
}

/// A level that is complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Completed {
    /// Which badge.
    pub badge: &'static Badge,
    /// The show.
    pub title_id: i32,
    /// The level of its owner, the show's top or the last before the secret one.
    pub tier: i32,
    /// The watch that made it complete.
    pub by: Option<Step>,
}

/// What is known of a show's badge on somebody's shelf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// The highest level the show allows, or the one its owner has if that is higher.
    pub top: i32,
    /// The one its owner has.
    pub level: i32,
    /// Whether its owner has everything of that level.
    pub is_complete: bool,
}

const fn place(episode: &ShownEpisode) -> Place {
    (Some(episode.season), Some(episode.number))
}

/// How many of these episodes, in the order they air, were seen without one missing; and the watch
/// that brought the last of the first `aired`.
fn seen_on_air(
    seen: &[&Viewing],
    episodes: &[ShownEpisode],
    aired: usize,
) -> (usize, Option<Step>) {
    let first = seen_near_airing(seen);
    let steps = episodes.iter().map_while(|one| first.get(&place(one)));
    let steps: Vec<Step> = steps.copied().collect();
    let last = steps.iter().take(aired).max_by_key(|step| step.at);
    (steps.len(), last.copied())
}

/// The same for what was tapped within so many days. The more of the first episodes are asked for,
/// the fewer windows have them all, so the most that one has is found by halves.
fn seen_in_one_go(
    (seen, days): (&[&Viewing], i32),
    episodes: &[ShownEpisode],
    aired: usize,
) -> (usize, Option<Step>) {
    let whole = |count: usize| -> Option<Step> {
        let wanted: HashSet<Place> = episodes.iter().take(count).map(place).collect();
        let steps = binge_steps(seen, days, |episode| wanted.contains(&episode));
        steps.get(count.checked_sub(1)?).copied()
    };
    let (mut most, mut too_many) = (0, episodes.len() + 1);
    while too_many - most > 1 {
        let middle = usize::midpoint(most, too_many);
        if whole(middle).is_some() {
            most = middle;
        } else {
            too_many = middle;
        }
    }
    (most, whole(aired.min(most)))
}

/// Up to when a show is complete for a badge at a level. `episodes` are its regular ones with a day,
/// in that order: of one without it nobody knows whether it aired.
fn until(
    (badge, top): (&Badge, i32),
    (seen, episodes): (&[&Viewing], &[ShownEpisode]),
    today: NaiveDate,
) -> Until {
    // Where it is tomorrow already, an episode of tomorrow can have been seen.
    let tomorrow = today + TimeDelta::days(1);
    let aired = episodes.partition_point(|one| one.air_date <= tomorrow);
    let days = badge.level(top).and_then(|level| level.basis.days);
    let (count, by) = match days {
        Some(days) => seen_in_one_go((seen, days), episodes, aired),
        None => seen_on_air(seen, episodes, aired),
    };
    let day = match episodes.get(count) {
        _ if count == 0 => NEVER,
        Some(missing) => missing.air_date,
        None => ALWAYS,
    };
    Until { day, by }
}

/// The highest level somebody has of each show's badge.
pub type Best = HashMap<About, i32>;

/// Those levels, of rows of code, title and tier.
pub fn best<'a>(held: impl IntoIterator<Item = (&'a str, Option<i32>, i32)>) -> Best {
    let mut best = Best::new();
    for (code, title, tier) in held {
        let badge = by_code(code).filter(|badge| badge.is_of_title());
        if let Some((badge, title)) = badge.zip(title) {
            let highest = best.entry((badge.code, title)).or_insert(tier);
            *highest = tier.max(*highest);
        }
    }
    best
}

fn titles_of<'a>(about: impl IntoIterator<Item = &'a About>) -> Vec<i32> {
    let titles: HashSet<i32> = about.into_iter().map(|(_, title)| *title).collect();
    let mut titles: Vec<i32> = titles.into_iter().collect();
    titles.sort_unstable();
    titles
}

type Counts = HashMap<i32, EpisodeCount>;

async fn count_episodes(work: &mut Work, best: &Best) -> Result<Counts, Failure> {
    let counts = work.regular_episodes(&titles_of(best.keys())).await?;
    let counts = counts.into_iter().map(|count| (count.title_id, count));
    Ok(counts.collect())
}

/// The highest level of a show, by how many episodes it has.
fn top_of(badge: &Badge, count: Option<&EpisodeCount>) -> i32 {
    badge.top_for(count.map_or(0, |count| count.regular))
}

/// The badges whose owner has the show's top level, as far as everybody knows of one: only those can
/// be complete.
fn at_top(best: &Best, counts: &Counts) -> Vec<(&'static Badge, i32, i32)> {
    let at_top = best.iter().filter_map(|((code, title), tier)| {
        let badge = by_code(code)?;
        let is_top = *tier >= top_of(badge, counts.get(title)).min(LAST_KNOWN);
        is_top.then_some((badge, *title, *tier))
    });
    let mut at_top: Vec<_> = at_top.collect();
    at_top.sort_unstable_by_key(|(badge, title, _)| (badge.code, *title));
    at_top
}

/// Works out each of these from the watches of its show.
async fn work_out(
    work: &mut Work,
    (levels, viewings): (&[(&'static Badge, i32, i32)], &[Viewing]),
    today: NaiveDate,
) -> Result<Vec<Until>, Failure> {
    let abouts: Vec<About> = levels.iter().map(|level| (level.0.code, level.1)).collect();
    let titles = titles_of(&abouts);
    let half_fetched = work.half_fetched(&titles).await?;
    let mut episodes: HashMap<i32, Vec<ShownEpisode>> = HashMap::new();
    for episode in work.shown_episodes_of(&titles).await? {
        episodes.entry(episode.title_id).or_default().push(episode);
    }
    let mut seen: HashMap<i32, Vec<&Viewing>> = HashMap::new();
    for watch in viewings {
        seen.entry(watch.title_id).or_default().push(watch);
    }
    let all = levels.iter().map(|(badge, title, tier)| {
        if half_fetched.contains(title) {
            return Until {
                day: NEVER,
                by: None,
            };
        }
        let seen = seen.get(title).map_or(&[][..], Vec::as_slice);
        let episodes = episodes.get(title).map_or(&[][..], Vec::as_slice);
        until((badge, *tier), (seen, episodes), today)
    });
    Ok(all.collect())
}

/// Works out and keeps which of these badges are complete. `viewings` are all watches of their shows.
/// `titles` are the shows that were looked at, or none for all: what was kept of them before goes.
pub async fn settle(
    work: &mut Work,
    (user, titles): (i32, Option<&[i32]>),
    (best, viewings): (&Best, &[Viewing]),
    today: NaiveDate,
) -> Result<Vec<Completed>, Failure> {
    // Read before the episodes: one that changes in between makes what is kept out of date.
    let counts = count_episodes(work, best).await?;
    let levels = at_top(best, &counts);
    let untils = work_out(work, (&levels, viewings), today).await?;
    let mut kept = Vec::new();
    let mut complete = Vec::new();
    for ((badge, title_id, tier), until) in levels.into_iter().zip(untils) {
        kept.push(Completion {
            code: badge.code.to_owned(),
            title_id,
            episode_changes: counts.get(&title_id).map_or(0, |count| count.changes),
            complete_until: until.day,
        });
        if today < until.day {
            complete.push(Completed {
                badge,
                title_id,
                tier,
                by: until.by,
            });
        }
    }
    work.save_completions((user, titles), &kept).await?;
    Ok(complete)
}

/// How the badges about shows on a shelf stand. It asks four things of the database at most, however
/// long the shelf is: the watches are read of those shows alone whose episodes changed since their
/// owner's badges were last worked out, and whose top level they have.
pub async fn standings(
    work: &mut Work,
    (user, stored): (i32, &[OnShelf]),
    now: DateTime<Utc>,
) -> Result<HashMap<About, Standing>, Failure> {
    let best = best(
        stored
            .iter()
            .map(|one| (one.code.as_str(), one.title_id, one.tier)),
    );
    if best.is_empty() {
        return Ok(HashMap::new());
    }
    let counts = count_episodes(work, &best).await?;
    let mut standings = HashMap::new();
    for ((code, title), tier) in &best {
        let top = by_code(code).map_or(0, |badge| top_of(badge, counts.get(title)));
        let standing = Standing {
            top: top.max(*tier),
            level: *tier,
            is_complete: false,
        };
        standings.insert((*code, *title), standing);
    }
    for about in complete_now(work, (user, &best, &counts), now).await? {
        if let Some(standing) = standings.get_mut(&about) {
            standing.is_complete = true;
        }
    }
    Ok(standings)
}

/// Which of these badges are complete at a moment.
async fn complete_now(
    work: &mut Work,
    (user, best, counts): (i32, &Best, &Counts),
    now: DateTime<Utc>,
) -> Result<Vec<About>, Failure> {
    let today = now.date_naive();
    let mut levels = at_top(best, counts);
    let abouts: Vec<About> = levels.iter().map(|level| (level.0.code, level.1)).collect();
    let mut complete = Vec::new();
    let mut known = HashSet::new();
    for kept in work.completions(user, &titles_of(&abouts)).await? {
        let changes = counts.get(&kept.title_id).map_or(0, |count| count.changes);
        let badge = by_code(&kept.code).filter(|_| changes == kept.episode_changes);
        let Some(badge) = badge else { continue };
        known.insert((badge.code, kept.title_id));
        if today < kept.complete_until {
            complete.push((badge.code, kept.title_id));
        }
    }
    levels.retain(|(badge, title, _)| !known.contains(&(badge.code, *title)));
    complete.retain(|about| best.contains_key(about));
    if levels.is_empty() {
        return Ok(complete);
    }
    let abouts: Vec<About> = levels.iter().map(|level| (level.0.code, level.1)).collect();
    let titles = titles_of(&abouts);
    let viewings = work.viewings_of((user, &titles), window(now)).await?;
    let untils = work_out(work, (&levels, &viewings), today).await?;
    let found = abouts.into_iter().zip(untils);
    complete.extend(
        found
            .filter(|(_, until)| today < until.day)
            .map(|(about, _)| about),
    );
    Ok(complete)
}

#[cfg(test)]
mod tests;

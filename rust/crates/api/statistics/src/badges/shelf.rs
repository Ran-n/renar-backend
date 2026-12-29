/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.770419
+ Revised: 	2026/12/29 18:33:55.100009
*/

//! Reading a shelf in the order it is shown, the streak, how close the next tiers are, and the
//! showcase that puts some first.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::{ApiError, moment};
use renar_platform_database::statistics::OnShelf;
use renar_platform_database::{Failure, Work};
use serde::Serialize;

use super::award::read_tallies;
use super::catalog::{Badge, CATALOG, Known, LAST_KNOWN, Level, SECRET, YEAR, by_code, secrets};
use super::complete::{Standing, standings};
use super::early;
use super::live::Tally;
use super::year::MONTHS;
use crate::streak::Run;

/// How many badges an owner can show first: one without a place goes after them all.
pub const SHOWCASE_MAX: usize = 6;

/// A title a badge is about.
#[derive(Debug, Serialize)]
pub struct Named {
    id: i32,
    title: String,
}

/// One earned tier. `count` is what it took: episodes, shows or days.
#[derive(Debug, Serialize)]
pub struct Earned {
    pub id: i32,
    code: &'static str,
    tier: i32,
    count: i32,
    #[serde(rename = "earned_at", serialize_with = "moment")]
    pub at: DateTime<Utc>,
    title: Option<Named>,
    /// The level of a streak, from 1 to 11: its tier is its days.
    rank: Option<i32>,
    /// Within how many days its level has to be reached, when that matters.
    days: Option<i32>,
    /// The highest level that the show it is about has episodes enough for.
    top_tier: Option<i32>,
    /// Whether it is that level and its owner has everything the show allows.
    is_complete: bool,
    /// For a whole year, the titles watched most in it, which its picture is made of.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    most_watched: Vec<i32>,
}

/// The same as its owner sees it.
#[derive(Debug, Serialize)]
pub struct Mine {
    #[serde(flatten)]
    pub badge: Earned,
    seen: bool,
}

impl Mine {
    /// Whether its card still has to be shown.
    pub fn is_waiting(&self) -> bool {
        let opens = by_code(self.badge.code).is_some_and(|badge| badge.opens_card(self.badge.tier));
        !self.seen && opens
    }
}

/// A daily streak as of the reader's day.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct StreakNow {
    current: i32,
    longest: i32,
}

/// How far the owner is with a badge.
#[derive(Debug, Serialize)]
pub struct Progress {
    code: &'static str,
    count: i32,
    next_threshold: Option<i32>,
    /// Within how many days, when that matters.
    next_days: Option<i32>,
    title: Option<Named>,
}

fn named(id: Option<i32>, title: Option<String>) -> Option<Named> {
    Some(Named {
        id: id?,
        title: title?,
    })
}

fn row(stored: OnShelf) -> Result<Mine, ApiError> {
    let unknown = || ApiError::Crash(format!("badge {} has no such tier", stored.id));
    let badge: &Badge = by_code(&stored.code).ok_or_else(unknown)?;
    let count = badge.needed(stored.tier).ok_or_else(unknown)?;
    Ok(Mine {
        badge: Earned {
            id: stored.id,
            code: badge.code,
            tier: stored.tier,
            count,
            at: stored.earned_at,
            title: named(stored.title_id, stored.title),
            rank: badge.is_streak().then(|| badge.rank(stored.tier)).flatten(),
            days: badge.level(stored.tier).and_then(|level| level.basis.days),
            top_tier: None,
            is_complete: false,
            most_watched: Vec::new(),
        },
        seen: stored.is_seen,
    })
}

impl Earned {
    /// Only the badge at the owner's best level can be complete, never the lower ones of the same show.
    fn stand(&mut self, standing: Standing) {
        self.top_tier = Some(standing.top);
        self.is_complete = standing.is_complete && self.tier == standing.level;
    }
}

/// Lets the level that is secret go unsaid of the shows where nobody earned it.
fn hide_top(shelf: &mut [Mine]) {
    let shown = shelf.iter().filter(|mine| mine.badge.tier == SECRET);
    let shown = shown.filter_map(|mine| Some((mine.badge.code, mine.badge.title.as_ref()?.id)));
    let shown: HashSet<(&str, i32)> = shown.collect();
    for mine in shelf {
        let title = mine.badge.title.as_ref().map(|title| title.id);
        let is_shown = title.is_some_and(|title| shown.contains(&(mine.badge.code, title)));
        if mine.badge.top_tier == Some(SECRET) && !is_shown {
            mine.badge.top_tier = Some(LAST_KNOWN);
        }
    }
}

/// How a shelf is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Newest first.
    Newest,
    /// Those the owner chose to show first, the rest newest first.
    Showcased,
}

/// Every tier an account earned, as `reader` may see it. Others don't hear of an early watch by the name of a
/// show on a badge.
pub async fn shelf(
    work: &mut Work,
    (user, order): (i32, Order),
    reader: i32,
) -> Result<Vec<Mine>, ApiError> {
    let codes: Vec<&str> = CATALOG.iter().map(|badge| badge.code).collect();
    let mut stored = work.shelf(user, &codes).await?;
    if reader != user {
        early::hide(work, (user, &mut stored), Utc::now()).await?;
    }
    if order == Order::Showcased {
        let last = i32::try_from(SHOWCASE_MAX + 1).unwrap_or(i32::MAX);
        // A stable sort: the rest stays newest first.
        stored.sort_by_key(|badge| badge.showcase_position.unwrap_or(last));
    }
    let standings = standings(work, (user, &stored), Utc::now()).await?;
    let hides_top = standings.values().any(|standing| standing.top == SECRET)
        && !work.has_level(reader, &secrets()).await?;
    let mut shelf: Vec<Mine> = stored.into_iter().map(row).collect::<Result<_, _>>()?;
    for mine in &mut shelf {
        let title = mine.badge.title.as_ref().map(|title| title.id);
        let about = title.and_then(|title| standings.get(&(mine.badge.code, title)));
        if let Some(standing) = about {
            mine.badge.stand(*standing);
        }
    }
    if hides_top {
        hide_top(&mut shelf);
    }
    picture_years(work, (user, reader), &mut shelf).await?;
    Ok(shelf)
}

/// Puts the titles most watched in it on the badge of each year. Others don't see a series there that its
/// viewer has only seen early.
async fn picture_years(
    work: &mut Work,
    (user, reader): (i32, i32),
    shelf: &mut [Mine],
) -> Result<(), Failure> {
    let years = shelf.iter_mut().filter(|mine| mine.badge.code == YEAR.code);
    let mut years: Vec<&mut Mine> = years.collect();
    if years.is_empty() {
        return Ok(());
    }
    let asked: Vec<i32> = years.iter().map(|mine| mine.badge.tier).collect();
    let mut titles = work.year_titles(user, &asked).await?;
    if reader != user {
        let pictured: Vec<i32> = titles.iter().map(|(_, title)| *title).collect();
        let early = work.only_seen_early(user, &pictured).await?;
        titles.retain(|(_, title)| !early.contains(title));
    }
    for (year, title) in titles {
        let of_year = years.iter_mut().find(|mine| mine.badge.tier == year);
        if let Some(mine) = of_year {
            mine.badge.most_watched.push(title);
        }
    }
    Ok(())
}

/// The streak as of `today`, the reader's local day.
pub async fn streak_of(work: &mut Work, user: i32, today: NaiveDate) -> Result<StreakNow, Failure> {
    let stored = work.streak(user).await?;
    let now = |run: Run| StreakNow {
        current: run.current(today),
        longest: run.longest,
    };
    let run = stored.map(|stored| Run {
        last_day: stored.last_day,
        days: stored.run_days,
        longest: stored.longest,
    });
    Ok(run.map(now).unwrap_or_default())
}

fn count_of(tally: &Tally, level: Option<Level>) -> i32 {
    let basis = level.map_or(MONTHS, |level| level.basis);
    i32::try_from(tally.steps(basis).len()).unwrap_or(i32::MAX)
}

/// The next level of a tally, of those its owner may know of.
fn next_of(tally: &Tally, known: Known) -> Option<Level> {
    let reached = tally.best().map_or(0, |level| level.tier);
    let mut levels = tally.badge.levels_for(known);
    levels.find(|level| level.tier > reached)
}

/// The level that a tally's count is told for: the next one, or the last reached when there is none.
fn told_level(tally: &Tally, next: Option<Level>) -> Option<Level> {
    next.or_else(|| tally.best())
        .or_else(|| tally.badge.levels().next())
}

/// The best count of a badge and what the next level needs, if the show is long enough for it; for a
/// badge about a title, the title the owner is furthest with.
async fn with_tiers(
    work: &mut Work,
    badge: &'static Badge,
    (tallies, known): (&[Tally], Known),
) -> Result<Progress, Failure> {
    let own = tallies.iter().filter(|tally| tally.badge == badge);
    let far = |tally: &Tally| {
        let level = told_level(tally, next_of(tally, known));
        let reached = tally.best().map_or(0, |level| level.tier);
        (reached, count_of(tally, level))
    };
    // The first of equals.
    let best = own.reduce(|best, next| if far(next) > far(best) { next } else { best });
    let title_id = best.and_then(|best| best.title_id);
    let mut next = match best {
        Some(best) => next_of(best, known),
        None => badge.levels().next(),
    };
    if let Some(title) = title_id {
        let episodes = work.regular_episodes(&[title]).await?;
        let top = badge.top_for(episodes.first().map_or(0, |count| count.regular));
        next = next.filter(|level| level.tier <= top);
    }
    let title = match title_id {
        Some(id) => named(Some(id), work.title_name(id).await?),
        None => None,
    };
    Ok(Progress {
        code: badge.code,
        count: best.map_or(0, |best| count_of(best, told_level(best, next))),
        next_threshold: next.map(|level| level.needed),
        next_days: next.and_then(|level| level.basis.days),
        title,
    })
}

/// Towards the months that a year needs.
fn towards_year(badge: &'static Badge, tallies: &[Tally]) -> Progress {
    let own = tallies.iter().find(|tally| tally.badge == badge);
    let count = own.map_or(0, |tally| count_of(tally, None));
    let ahead = badge.thresholds.iter().find(|needed| **needed > count);
    Progress {
        code: badge.code,
        count,
        next_threshold: ahead.copied(),
        next_days: None,
        title: None,
    }
}

/// Towards the first milestone never reached: a milestone is earned once, so a new run aims past
/// the longest one.
fn towards_milestone(badge: &'static Badge, streak: StreakNow, known: Known) -> Progress {
    let mut ahead = badge.levels_for(known);
    let ahead = ahead.find(|level| level.needed > streak.longest);
    Progress {
        code: badge.code,
        count: streak.current,
        next_threshold: ahead.map(|level| level.needed),
        next_days: None,
        title: None,
    }
}

/// For every badge, how far the account is.
pub async fn progress(
    work: &mut Work,
    user: i32,
    today: NaiveDate,
) -> Result<Vec<Progress>, Failure> {
    let (_, tallies) = read_tallies(work, user, Utc::now()).await?;
    let streak = streak_of(work, user, today).await?;
    let known = if work.has_level(user, &secrets()).await? {
        Known::Every
    } else {
        Known::Open
    };
    let mut all = Vec::with_capacity(CATALOG.len());
    for badge in &CATALOG {
        all.push(if badge.is_streak() {
            towards_milestone(badge, streak, known)
        } else if badge.is_year() {
            towards_year(badge, &tallies)
        } else {
            with_tiers(work, badge, (&tallies, known)).await?
        });
    }
    Ok(all)
}

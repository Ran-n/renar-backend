/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.770419
+ Revised: 	2026/12/27 18:04:51.679080
*/

//! Reading a shelf in the order it is shown, the streak, how close the next tiers are, and the
//! showcase that puts some first.

use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::{ApiError, moment};
use renar_platform_database::statistics::OnShelf;
use renar_platform_database::{Failure, Work};
use serde::Serialize;

use super::award::read_tallies;
use super::catalog::{Badge, CATALOG, YEAR, by_code, streak_milestones};
use super::live::Tally;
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
            most_watched: Vec::new(),
        },
        seen: stored.is_seen,
    })
}

/// How a shelf is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Newest first.
    Newest,
    /// Those the owner chose to show first, the rest newest first.
    Showcased,
}

/// Every tier an account earned.
pub async fn shelf(work: &mut Work, (user, order): (i32, Order)) -> Result<Vec<Mine>, ApiError> {
    let codes: Vec<&str> = CATALOG.iter().map(|badge| badge.code).collect();
    let mut stored = work.shelf(user, &codes).await?;
    if order == Order::Showcased {
        let last = i32::try_from(SHOWCASE_MAX + 1).unwrap_or(i32::MAX);
        // A stable sort: the rest stays newest first.
        stored.sort_by_key(|badge| badge.showcase_position.unwrap_or(last));
    }
    let mut shelf: Vec<Mine> = stored.into_iter().map(row).collect::<Result<_, _>>()?;
    picture_years(work, user, &mut shelf).await?;
    Ok(shelf)
}

/// Puts the titles most watched in it on the badge of each year.
async fn picture_years(work: &mut Work, user: i32, shelf: &mut [Mine]) -> Result<(), Failure> {
    let years = shelf.iter_mut().filter(|mine| mine.badge.code == YEAR.code);
    let mut years: Vec<&mut Mine> = years.collect();
    if years.is_empty() {
        return Ok(());
    }
    let asked: Vec<i32> = years.iter().map(|mine| mine.badge.tier).collect();
    for (year, title) in work.year_titles(user, &asked).await? {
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

fn count_of(tally: &Tally) -> i32 {
    i32::try_from(tally.reached.len()).unwrap_or(i32::MAX)
}

/// The best count of a badge and the next tier's threshold; for a badge about a title, the title
/// the owner is furthest with.
async fn with_tiers(
    work: &mut Work,
    badge: &'static Badge,
    tallies: &[Tally],
) -> Result<Progress, Failure> {
    let own = tallies.iter().filter(|tally| tally.badge == badge);
    // The first of equals.
    let best = own.reduce(|best, next| {
        if next.reached.len() > best.reached.len() {
            next
        } else {
            best
        }
    });
    let count = best.map_or(0, count_of);
    let title = match best.and_then(|best| best.title_id) {
        Some(id) => named(Some(id), work.title_name(id).await?),
        None => None,
    };
    let ahead = badge.thresholds.iter().find(|needed| **needed > count);
    Ok(Progress {
        code: badge.code,
        count,
        next_threshold: ahead.copied(),
        title,
    })
}

/// Towards the first milestone never reached: a milestone is earned once, so a new run aims past
/// the longest one.
fn towards_milestone(badge: &'static Badge, streak: StreakNow) -> Progress {
    let ahead = streak_milestones().find(|days| *days > streak.longest);
    Progress {
        code: badge.code,
        count: streak.current,
        next_threshold: ahead,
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
    let mut all = Vec::with_capacity(CATALOG.len());
    for badge in &CATALOG {
        all.push(if badge.is_streak() {
            towards_milestone(badge, streak)
        } else {
            with_tiers(work, badge, &tallies).await?
        });
    }
    Ok(all)
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:59.910084
+ Revised: 	2026/12/29 18:33:54.964330
*/

//! What a new watch earns, without reading the whole history.
//!
//! It gives exactly what the whole history would, or says that it can't. A watch counts for the
//! badges about its own title, which that title's watches alone decide, and for the streak, which the
//! stored one is enough for. It rarely is a premiere, a finale or an episode that leaked; then, and
//! whenever anything but a newer watch changed, an import among it, the whole history is read.

use std::collections::HashSet;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use renar_platform_database::statistics::{Due, Evaluation, Streak, Viewing};
use renar_platform_database::{Failure, Work};

use super::award::{Award, ENDED, Found, reached, window};
use super::catalog::{DAILY_STREAK, streak_milestones};
use super::live;

/// What came of looking only at the news.
pub enum Look {
    /// Nothing changed.
    Nothing,
    /// It gives what the whole history would.
    Enough(Found, Evaluation),
    /// Only the whole history tells.
    TooLittle,
}

/// The streak with one more watch. None for a day before the last one, which could join two runs.
fn go_on(streak: Streak, day: NaiveDate) -> Option<Streak> {
    let run_days = match (day - streak.last_day).num_days() {
        ..0 => return None,
        0 => return Some(streak),
        1 => streak.run_days + 1,
        _ => 1,
    };
    Some(Streak {
        last_day: day,
        run_days,
        longest: streak.longest.max(run_days),
    })
}

/// The streak after these watches, oldest first, with the milestones they reached. Another watch of a day that
/// reached one is given with it too, as a watch dated ahead can have been looked at before it: the first of a
/// day dates the milestone, and one that is held keeps its day unless this is earlier.
fn streak_after(mut streak: Streak, watches: &[Viewing]) -> Option<(Streak, Vec<Award>)> {
    let mut awards: Vec<Award> = Vec::new();
    for watch in watches {
        streak = go_on(streak, live::local_day(watch))?;
        let is_first = awards.iter().all(|award| award.tier != streak.run_days);
        let mut reachable = streak_milestones().take_while(|days| *days <= streak.run_days);
        if is_first && reachable.any(|days| days == streak.run_days) {
            awards.push(Award {
                badge: &DAILY_STREAK,
                title_id: None,
                tier: streak.run_days,
                earned_at: watch.at,
                is_tapped: true,
            });
        }
    }
    Some((streak, awards))
}

/// Whether all of them were tapped in the year it is now, and none is dated ahead.
fn are_of_now(watches: &[Viewing], now: DateTime<Utc>) -> bool {
    let (first, last) = window(now);
    watches.iter().all(|watch| {
        let is_dated = (first..=last).contains(&watch.at);
        is_dated && live::local_day(watch).year() >= now.year()
    })
}

/// Whether one of them is a premiere, a finale or a leaked episode that counts.
async fn is_for_many_shows(work: &mut Work, watches: &[Viewing]) -> Result<bool, Failure> {
    let candidates = live::seen_on_air(watches);
    let finales = if candidates.is_empty() {
        Vec::new()
    } else {
        work.last_episodes(&candidates, &ENDED).await?
    };
    Ok(live::counts_for_many_shows(watches, &finales))
}

/// What these new watches earn.
async fn earned(
    work: &mut Work,
    (user, watches): (i32, &[Viewing]),
    now: DateTime<Utc>,
) -> Result<Option<Found>, Failure> {
    let stored = work
        .streak(user)
        .await?
        .filter(|streak| streak.run_days > 0);
    if !are_of_now(watches, now) || is_for_many_shows(work, watches).await? {
        return Ok(None);
    }
    let Some((streak, milestones)) = stored.and_then(|streak| streak_after(streak, watches)) else {
        return Ok(None);
    };
    let titles: HashSet<i32> = watches.iter().map(|watch| watch.title_id).collect();
    let titles: Vec<i32> = titles.into_iter().collect();
    let theirs = work.viewings_of((user, &titles), window(now)).await?;
    let tallies = live::of_titles(&theirs);
    let awards = tallies.iter().flat_map(reached).chain(milestones);
    Ok(Some(Found {
        awards: awards.collect(),
        streak: Some(streak),
        viewings: theirs,
        titles: Some(titles),
        gone: Vec::new(),
    }))
}

/// Looks at what is new of an account since the last evaluation.
pub async fn look(
    work: &mut Work,
    (user, due, last): (i32, Option<Due>, Evaluation),
    now: DateTime<Utc>,
) -> Result<Look, Failure> {
    if last.whole_from <= now || work.has_changed_titles(user, last.evaluated_at).await? {
        return Ok(Look::TooLittle);
    }
    let watches = match due {
        None => return Ok(Look::Nothing),
        Some(Due::Everything) => return Ok(Look::TooLittle),
        Some(Due::Since(event)) => work.tapped_since(user, event).await?,
    };
    let found = earned(work, (user, &watches), now).await?;
    Ok(found.map_or(Look::TooLittle, |found| Look::Enough(found, last)))
}

#[cfg(test)]
mod tests;

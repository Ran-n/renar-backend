/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.432791
+ Revised: 	2026/12/29 15:34:00.763975
*/

//! What somebody hears of the badges that an evaluation found: one notification for each badge, of
//! the highest level it reached, and one when a level is complete.
//!
//! What came of an import or of new rules isn't news, and neither is a level reached by a watch that
//! wasn't tapped here. Those are on the shelf at once, seen already.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, TimeDelta, Utc};
use renar_platform_database::statistics::{NewBadge, Waiting};
use renar_platform_database::{Failure, Notice, Work};

use super::award::{Award, KIND, Telling};
use super::catalog::Badge;
use super::complete::Completed;
use super::texts::{self, Extent, Reached};

/// An account's first evaluation tells only the tiers reached this recently: the rest were earned
/// before badges existed.
const NEWS_DAYS: i64 = 1;
/// A tap is dated a moment before its line is written.
const WRITING: TimeDelta = TimeDelta::minutes(1);

/// Whom the awards of one evaluation are told.
pub struct Owner {
    pub id: i32,
    language: String,
    /// Tiers reached before this are not news.
    news_from: Option<DateTime<Utc>>,
}

/// The badge of an award or a level: its code and title.
type About = (&'static str, Option<i32>);

/// What an evaluation found to give or to tell.
pub struct Findings<'a> {
    /// The levels that weren't held.
    pub new: &'a [Award],
    /// The highest level of each badge, the new ones included.
    pub best: &'a HashMap<About, i32>,
    /// The levels that are complete for the first time.
    pub complete: &'a [Completed],
}

impl Owner {
    /// The account, its row held, and from when on a tier is news to it. None when it was deleted.
    pub async fn hold(work: &mut Work, id: i32, telling: Telling) -> Result<Option<Self>, Failure> {
        let Some(language) = work.hold_badge_owner(id).await? else {
            return Ok(None);
        };
        // Every evaluation with a tap stores the streak.
        let is_known = work.streak(id).await?.is_some();
        let news_from = match telling {
            Telling::Nothing => Some(DateTime::<Utc>::MAX_UTC),
            Telling::News => (!is_known).then(|| Utc::now() - TimeDelta::days(NEWS_DAYS)),
        };
        Ok(Some(Self {
            id,
            language,
            news_from,
        }))
    }

    /// Leaves out what an import or new rules brought.
    pub fn hears_of(&mut self, waiting: Option<Waiting>) {
        let news_from = waiting.and_then(|waiting| waiting.news_from);
        self.news_from = self.news_from.max(news_from.map(|from| from - WRITING));
    }

    fn is_news(&self, at: DateTime<Utc>) -> bool {
        self.news_from.is_none_or(|from| at >= from)
    }
}

async fn tell(
    work: &mut Work,
    owner: &Owner,
    (reached, title_id): (Reached<'_>, Option<i32>),
) -> Result<(), Failure> {
    let about = match title_id {
        Some(title) => work.title_name(title).await?,
        None => None,
    };
    let (title, body) = texts::message(&owner.language, reached, about.as_deref());
    let notice = Notice {
        kind: KIND,
        title: &title,
        body: &body,
        ..Notice::default()
    };
    work.notify(owner.id, &notice).await
}

/// Whether an award is told. Of the levels of one badge only the best is; each year is a badge of its
/// own.
fn is_told(owner: &Owner, award: &Award, best: &HashMap<About, i32>) -> bool {
    let highest = best.get(&(award.badge.code, award.title_id));
    let is_best = award.badge.is_year() || highest == Some(&award.tier);
    award.is_tapped && is_best && owner.is_news(award.earned_at)
}

/// Gives these tiers, each once, and says which it gave. The insert itself decides, so a race can't
/// tell someone twice.
async fn give(
    work: &mut Work,
    owner: &Owner,
    awards: &[(Award, bool)],
) -> Result<Vec<(Award, bool)>, Failure> {
    let now = Utc::now();
    let badge = |(award, is_told): &(Award, bool)| NewBadge {
        seen_at: (!is_told).then_some(now),
        ..award.stored()
    };
    let badges: Vec<_> = awards.iter().map(badge).collect();
    let given = work.add_badges(owner.id, &badges).await?;
    let mut given: HashSet<_> = given.into_iter().collect();
    let mut awards = awards.to_vec();
    awards.retain(|(award, _)| {
        given.remove(&(award.badge.code.to_owned(), award.title_id, award.tier))
    });
    for (award, _) in &awards {
        let (code, tier, user) = (award.badge.code, award.tier, owner.id);
        tracing::info!("badge awarded: user={user} badge={code} tier={tier}");
    }
    Ok(awards)
}

const fn reached(badge: &Badge, tier: i32, extent: Extent) -> Reached<'_> {
    Reached {
        badge,
        tier,
        extent,
    }
}

/// Gives what is new and tells its owner. A level that is complete with the watch that earned it is
/// told once, as complete. Gives what was awarded.
pub async fn give_all(
    work: &mut Work,
    owner: &Owner,
    findings: Findings<'_>,
) -> Result<Vec<Award>, Failure> {
    let complete = findings.complete.iter();
    let complete: HashSet<(About, i32)> = complete.map(level_of).collect();
    let mut told = HashSet::new();
    let mut given = Vec::new();
    let new = findings.new.iter();
    let new = new.map(|award| (*award, is_told(owner, award, findings.best)));
    let new: Vec<_> = new.collect();
    for (award, is_told) in give(work, owner, &new).await? {
        given.push(award);
        if is_told {
            let level = ((award.badge.code, award.title_id), award.tier);
            let extent = if complete.contains(&level) {
                Extent::Complete
            } else {
                Extent::Reached
            };
            let reached = reached(award.badge, award.tier, extent);
            tell(work, owner, (reached, award.title_id)).await?;
            told.insert(level);
        }
    }
    for one in findings.complete {
        let is_news = one
            .by
            .is_some_and(|by| by.is_tapped && owner.is_news(by.at));
        if is_news && !told.contains(&level_of(one)) {
            let reached = reached(one.badge, one.tier, Extent::Complete);
            tell(work, owner, (reached, Some(one.title_id))).await?;
        }
    }
    Ok(given)
}

const fn level_of(complete: &Completed) -> (About, i32) {
    let about = (complete.badge.code, Some(complete.title_id));
    (about, complete.tier)
}

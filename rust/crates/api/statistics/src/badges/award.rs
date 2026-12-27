/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.447545
+ Revised: 	2026/12/27 16:49:17.268477
*/

//! Working the badges out: after a watch is saved, and for everything someone did before.

use std::collections::HashSet;
use std::pin::Pin;

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::App;
use renar_platform_database::statistics::{NewBadge, Streak, Tapped};
use renar_platform_database::{Database, Failure, Notice, Work};

use super::catalog::Badge;
use super::live::{self, Tally};
use super::{texts, year};
use crate::streak::last_run;

const KIND: &str = "badge_earned";
/// The statuses of a show that will not go on.
const ENDED: [&str; 2] = ["Ended", "Canceled"];
/// An account's first evaluation tells only the tiers reached this recently: the rest were earned
/// before badges existed.
const NEWS_DAYS: i64 = 1;
/// Renar is younger than this: an earlier or a future tap came from an export imported before
/// 0.32.0, which could carry any date.
const FIRST_TAP_UNIX: i64 = 1_577_836_800;
const CLOCK_SLACK_DAYS: i64 = 1;

/// Whether the owner hears of what is awarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Telling {
    /// With a notification, and a card for the tiers that have one.
    News,
    /// On the shelf at once, already seen: for what was earned before badges existed.
    Nothing,
}

/// One tier of one badge, and when it was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Award {
    /// Which badge.
    pub badge: &'static Badge,
    /// The title it is about.
    pub title_id: Option<i32>,
    /// Its tier.
    pub tier: i32,
    /// When it was reached.
    pub earned_at: DateTime<Utc>,
}

/// Whom the awards of one evaluation are told.
struct Owner {
    id: i32,
    language: String,
    /// Tiers reached before this are not news.
    news_from: Option<DateTime<Utc>>,
}

/// The tiers a tally is enough for, lowest first.
fn reached(tally: &Tally) -> impl Iterator<Item = Award> {
    let moments = &tally.reached;
    let steps = tally.badge.steps();
    let enough = steps.take_while(|(_, needed)| *needed <= moments.len());
    enough.filter_map(|(tier, needed)| {
        Some(Award {
            badge: tally.badge,
            title_id: tally.title_id,
            tier,
            earned_at: *moments.get(needed.checked_sub(1)?)?,
        })
    })
}

/// From when to when a tap can be one.
pub(super) fn possible_taps() -> (DateTime<Utc>, DateTime<Utc>) {
    let first = DateTime::from_timestamp(FIRST_TAP_UNIX, 0).unwrap_or_default();
    (first, Utc::now() + TimeDelta::days(CLOCK_SLACK_DAYS))
}

/// The watches that count for a live badge, and the tallies of all of them.
pub(super) async fn read_tallies(
    work: &mut Work,
    user: i32,
) -> Result<(Vec<Tapped>, Vec<Tally>), Failure> {
    let watches = work.tapped_watches(user, possible_taps()).await?;
    let candidates = live::seen_on_air(&watches);
    let finales = work.last_episodes(&candidates, &ENDED).await?;
    let mut tallies = live::tallies(&watches, &finales);
    tallies.push(year::so_far(&watches, Utc::now()));
    Ok((watches, tallies))
}

async fn tell(work: &mut Work, owner: &Owner, award: &Award) -> Result<(), Failure> {
    let about = match award.title_id {
        Some(title) => work.title_name(title).await?,
        None => None,
    };
    let (title, body) =
        texts::message(&owner.language, (award.badge, award.tier), about.as_deref());
    let notice = Notice {
        kind: KIND,
        title: &title,
        body: &body,
        ..Notice::default()
    };
    work.notify(owner.id, &notice).await
}

/// Gives a tier, once. The insert itself decides, so a race can't tell someone twice.
async fn give(work: &mut Work, owner: &Owner, award: &Award) -> Result<bool, Failure> {
    let is_news = owner.news_from.is_none_or(|from| award.earned_at >= from);
    let badge = NewBadge {
        code: award.badge.code,
        title_id: award.title_id,
        tier: award.tier,
        earned_at: award.earned_at,
        seen_at: (!is_news).then(Utc::now),
    };
    let is_given = work.add_badge(owner.id, &badge).await?;
    if is_given {
        let (code, tier, user) = (award.badge.code, award.tier, owner.id);
        tracing::info!("badge awarded: user={user} badge={code} tier={tier}");
        if is_news {
            tell(work, owner, award).await?;
        }
    }
    Ok(is_given)
}

/// The account, its row held, and from when on a tier is news to it.
async fn owner(work: &mut Work, id: i32, telling: Telling) -> Result<Option<Owner>, Failure> {
    let Some(language) = work.hold_badge_owner(id).await? else {
        return Ok(None);
    };
    // Every evaluation with a watch stores the streak.
    let is_known = work.streak(id).await?.is_some();
    let news_from = match telling {
        Telling::Nothing => Some(DateTime::<Utc>::MAX_UTC),
        Telling::News => (!is_known).then(|| Utc::now() - TimeDelta::days(NEWS_DAYS)),
    };
    Ok(Some(Owner {
        id,
        language,
        news_from,
    }))
}

/// Awards whatever an account reached and doesn't have, and commits. It holds the account's row,
/// so of two saves at once the second sees the first one's watch.
///
/// # Errors
///
/// When the database fails; nothing is changed then.
pub async fn evaluate(
    database: &Database,
    user: i32,
    telling: Telling,
) -> Result<Vec<Award>, Failure> {
    let mut work = database.begin().await?;
    let Some(owner) = owner(&mut work, user, telling).await? else {
        return Ok(Vec::new());
    };
    let (watches, tallies) = read_tallies(&mut work, user).await?;
    let run = last_run(watches.iter().map(live::local_day));
    let streak = run.map(|run| Streak {
        last_day: run.last_day,
        run_days: run.days,
        longest: run.longest,
    });
    work.save_streak(user, streak).await?;
    let held = work.held_badges(user).await?;
    let held: HashSet<_> = held.into_iter().collect();
    let mut given = Vec::new();
    let years = year::earned(&watches, Utc::now());
    for award in tallies.iter().flat_map(reached).chain(years) {
        let key = (award.badge.code.to_owned(), award.title_id, award.tier);
        if !held.contains(&key) && give(&mut work, &owner, &award).await? {
            given.push(award);
        }
    }
    work.commit().await?;
    Ok(given)
}

/// What [`App::watched`] calls. A failure is logged and never undoes or refuses the watch.
#[must_use]
pub fn after_watch(app: App, user: i32) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        match evaluate(&app.database, user, Telling::News).await {
            Ok(given) if given.is_empty() => {}
            Ok(_) => {
                app.events.publish(user, KIND);
                app.events.publish(user, "notification_changed");
            }
            Err(failure) => {
                app.database.heal(&failure);
                tracing::error!("badges not worked out for user={user}: {failure}");
            }
        }
    })
}

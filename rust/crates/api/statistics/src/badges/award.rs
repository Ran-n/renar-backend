/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.447545
+ Revised: 	2026/12/27 18:04:51.466424
*/

//! Working the badges out: after a watch is saved, from what is new (`news.rs`), and for everything
//! someone did before.

use std::collections::HashSet;
use std::pin::Pin;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::App;
use renar_platform_database::statistics::{Evaluation, NewBadge, Streak, Tapped};
use renar_platform_database::{Database, Failure, Notice, Work};

use super::catalog::{Badge, YEAR};
use super::live::{self, Tally};
use super::news::{self, Look};
use super::{texts, year};
use crate::streak::last_run;

const KIND: &str = "badge_earned";
/// The statuses of a show that will not go on.
pub(super) const ENDED: [&str; 2] = ["Ended", "Canceled"];
/// An account's first evaluation tells only the tiers reached this recently: the rest were earned
/// before badges existed.
const NEWS_DAYS: i64 = 1;
/// Renar is younger than this: an earlier or a future tap came from an export imported before
/// 0.32.0, which could carry any date.
const FIRST_TAP_UNIX: i64 = 1_577_836_800;
const CLOCK_SLACK_DAYS: i64 = 1;
/// Whoever waits longer than this was forgotten: a watch is looked at right after it.
const OVERDUE: TimeDelta = TimeDelta::minutes(1);
const OVERDUE_AT_ONCE: i64 = 1000;
const LOOK_EVERY: Duration = Duration::from_mins(1);

/// A tier an account has: the badge's code, its title and the tier.
type Held = (String, Option<i32>, i32);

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
pub(super) fn reached(tally: &Tally) -> impl Iterator<Item = Award> {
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

/// The watches that count for a live badge, and the tallies of all of them.
pub(super) async fn read_tallies(
    work: &mut Work,
    user: i32,
    now: DateTime<Utc>,
) -> Result<(Vec<Tapped>, Vec<Tally>), Failure> {
    let watches = work.tapped_watches(user, window(now)).await?;
    let candidates = live::seen_on_air(&watches);
    let finales = work.last_episodes(&candidates, &ENDED).await?;
    let mut tallies = live::tallies(&watches, &finales);
    tallies.push(year::so_far(&watches, now));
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

/// What an evaluation found: the awards to give, unless they are held, and the streak.
pub(super) struct Found {
    pub(super) awards: Vec<Award>,
    pub(super) streak: Option<Streak>,
}

/// The first and the last moment of a tap that counts.
pub(super) fn window(now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let first = DateTime::from_timestamp(FIRST_TAP_UNIX, 0).unwrap_or_default();
    (first, now + TimeDelta::days(CLOCK_SLACK_DAYS))
}

/// What the whole history earns.
async fn whole_history(work: &mut Work, user: i32, now: DateTime<Utc>) -> Result<Found, Failure> {
    let (watches, tallies) = read_tallies(work, user, now).await?;
    let run = last_run(watches.iter().map(live::local_day));
    let streak = run.map(|run| Streak {
        last_day: run.last_day,
        run_days: run.days,
        longest: run.longest,
    });
    let years = year::earned(&watches, now);
    let awards = tallies.iter().flat_map(reached).chain(years).collect();
    Ok(Found { awards, streak })
}

/// From when on the same watches earn something else: a year ends, or one that is dated in the
/// future begins to count.
async fn whole_again_from(
    work: &mut Work,
    user: i32,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, Failure> {
    let ahead = work.first_tapped_after(user, window(now).1).await?;
    let counts_from = ahead.map(|at| at - TimeDelta::days(CLOCK_SLACK_DAYS));
    let first = [counts_from, year::next_end(now)].into_iter().flatten();
    Ok(first.min().unwrap_or(now))
}

/// Pictures again the badges of the years that ended since the last look: one given by hand before
/// that lacks its last days.
async fn picture_ended_years(
    work: &mut Work,
    (user, last): (i32, Option<Evaluation>),
    (held, now): (&HashSet<Held>, DateTime<Utc>),
) -> Result<(), Failure> {
    for (code, _, year) in held {
        let is_new = year::end_of(*year)
            .is_some_and(|end| end <= now && last.is_none_or(|last| last.evaluated_at < end));
        if code == YEAR.code && is_new {
            work.picture_year(user, *year).await?;
        }
    }
    Ok(())
}

/// Which history an evaluation reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    /// All of it.
    Whole,
    /// What is new, when that is enough to know what the whole would earn.
    News,
}

/// Awards what an account reached and doesn't have, and commits. It holds the account's row, so of
/// two at once the second sees what the first did.
pub(super) async fn evaluate_at(
    database: &Database,
    (user, telling, reading): (i32, Telling, Reading),
    now: DateTime<Utc>,
) -> Result<Vec<Award>, Failure> {
    let mut work = database.begin().await?;
    let Some(owner) = owner(&mut work, user, telling).await? else {
        return Ok(Vec::new());
    };
    let due = work.badge_due(user).await?;
    let last = work.last_evaluation(user).await?;
    let news = match (reading, last) {
        (Reading::News, Some(last)) => news::look(&mut work, (user, due, last), now).await?,
        _ => Look::TooLittle,
    };
    let held: HashSet<Held> = work.held_badges(user).await?.into_iter().collect();
    let (found, whole_from) = match news {
        Look::Nothing => return Ok(Vec::new()),
        Look::Enough(found, last) => (found, last.whole_from),
        Look::TooLittle => {
            picture_ended_years(&mut work, (user, last), (&held, now)).await?;
            let whole_from = whole_again_from(&mut work, user, now).await?;
            (whole_history(&mut work, user, now).await?, whole_from)
        }
    };
    work.save_streak(user, found.streak).await?;
    work.save_evaluation(user, whole_from).await?;
    if due.is_some() {
        work.settle_badge_due(user).await?;
    }
    let mut given = Vec::new();
    for award in found.awards {
        let key = (award.badge.code.to_owned(), award.title_id, award.tier);
        if !held.contains(&key) && give(&mut work, &owner, &award).await? {
            given.push(award);
        }
    }
    work.commit().await?;
    Ok(given)
}

/// Awards whatever an account's whole history earns and it doesn't have.
///
/// # Errors
///
/// When the database fails; nothing is changed then.
pub async fn evaluate(
    database: &Database,
    user: i32,
    telling: Telling,
) -> Result<Vec<Award>, Failure> {
    evaluate_at(database, (user, telling, Reading::Whole), Utc::now()).await
}

/// What [`App::watched`] calls. A failure is logged and never undoes or refuses the watch: the
/// account stays due.
#[must_use]
pub fn after_watch(app: App, user: i32) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        let asked = (user, Telling::News, Reading::News);
        match evaluate_at(&app.database, asked, Utc::now()).await {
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

/// Has the badges of whoever waited too long worked out, for ever: a server that stopped left them,
/// or this one had too many at once.
pub async fn keep_overdue(app: App) {
    loop {
        let before = Utc::now() - OVERDUE;
        match app.database.overdue_badges(before, OVERDUE_AT_ONCE).await {
            Ok(overdue) => overdue.into_iter().for_each(|user| app.watched(user)),
            Err(failure) => {
                app.database.heal(&failure);
                tracing::error!("whose badges are overdue can't be read: {failure}");
            }
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

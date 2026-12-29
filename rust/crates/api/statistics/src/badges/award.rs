/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.447545
+ Revised: 	2026/12/29 17:07:23.456328
*/

//! Working the badges out: after a watch is saved, from what is new (`news.rs`), and for everything
//! someone did before.

use std::collections::HashMap;
use std::pin::Pin;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::App;
use renar_platform_database::statistics::{Evaluation, HeldBadge, NewBadge, Streak, Viewing};
use renar_platform_database::{Database, Failure, Work};

use super::catalog::{Badge, YEAR, by_code, ranked};
use super::complete::{self, Completed};
use super::early;
use super::live::{self, Tally};
use super::news::{self, Look};
use super::telling::{self, Findings, Owner};
use super::year;
use crate::streak::last_run;

pub(super) const KIND: &str = "badge_earned";
/// The statuses of a show that will not go on.
pub(super) const ENDED: [&str; 2] = ["Ended", "Canceled"];
/// Renar is younger than this: an earlier or a future tap came from an export imported before
/// 0.32.0, which could carry any date.
const FIRST_TAP_UNIX: i64 = 1_577_836_800;
const CLOCK_SLACK_DAYS: i64 = 1;
/// Whoever waits longer than this was forgotten: a watch is looked at right after it.
const OVERDUE: TimeDelta = TimeDelta::minutes(1);
const OVERDUE_AT_ONCE: i64 = 1000;
const LOOK_EVERY: Duration = Duration::from_mins(1);
const CHANGED_AT_ONCE: i64 = 500;

/// A level: the badge's code, its title and the tier.
pub(super) type Key = (&'static str, Option<i32>, i32);
/// The levels an account has.
type Held = HashMap<Key, HeldBadge>;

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
    /// Whether the watch that reached it was tapped in Renar.
    pub is_tapped: bool,
}

impl Award {
    /// As it is stored, not seen yet.
    pub(super) const fn stored(&self) -> NewBadge<'static> {
        NewBadge {
            code: self.badge.code,
            title_id: self.title_id,
            tier: self.tier,
            earned_at: self.earned_at,
            seen_at: None,
        }
    }

    pub(super) const fn key(&self) -> Key {
        (self.badge.code, self.title_id, self.tier)
    }
}

/// The levels a tally is enough for, lowest first. A streak ends with the one its days reach.
pub(super) fn reached(tally: &Tally) -> impl Iterator<Item = Award> {
    let longest = tally.counts.iter().map(|(_, steps)| steps.len()).max();
    let longest = i32::try_from(longest.unwrap_or_default()).unwrap_or(i32::MAX);
    let levels = tally.badge.levels();
    let within = levels.take_while(move |level| level.needed <= longest);
    within.filter_map(|level| {
        let step = tally.reached(&level)?;
        Some(Award {
            badge: tally.badge,
            title_id: tally.title_id,
            tier: level.tier,
            earned_at: step.at,
            is_tapped: step.is_tapped,
        })
    })
}

/// The watches that count for a live badge, and the tallies of all of them.
pub(super) async fn read_tallies(
    work: &mut Work,
    user: i32,
    now: DateTime<Utc>,
) -> Result<(Vec<Viewing>, Vec<Tally>), Failure> {
    let watches = work.viewings(user, window(now)).await?;
    let candidates = live::seen_on_air(&watches);
    let finales = work.last_episodes(&candidates, &ENDED).await?;
    let mut tallies = live::tallies(&watches, &finales);
    tallies.push(year::so_far(&watches, now));
    Ok((watches, tallies))
}

/// What an evaluation found: the awards to give, unless they are held, and the streak.
pub(super) struct Found {
    pub(super) awards: Vec<Award>,
    pub(super) streak: Option<Streak>,
    /// Every watch of the shows it looked at.
    pub(super) viewings: Vec<Viewing>,
    /// Those shows; none when it was all of them.
    pub(super) titles: Option<Vec<i32>>,
    /// The levels that only a leak which was none is enough for.
    pub(super) gone: Vec<Key>,
}

/// The first and the last moment of a tap that counts.
pub(super) fn window(now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let first = DateTime::from_timestamp(FIRST_TAP_UNIX, 0).unwrap_or_default();
    (first, now + TimeDelta::days(CLOCK_SLACK_DAYS))
}

/// What the whole history earns.
async fn whole_history(work: &mut Work, user: i32, now: DateTime<Utc>) -> Result<Found, Failure> {
    let (watches, tallies) = read_tallies(work, user, now).await?;
    let run = last_run(live::taps(&watches).map(live::local_day));
    let streak = run.map(|run| Streak {
        last_day: run.last_day,
        run_days: run.days,
        longest: run.longest,
    });
    let years = year::earned(&watches, now);
    let awards: Vec<Award> = tallies.iter().flat_map(reached).chain(years).collect();
    let gone = early::given_for_nothing(work, &watches, &awards).await?;
    Ok(Found {
        awards,
        streak,
        viewings: watches,
        titles: None,
        gone,
    })
}

/// From when on the same watches earn something else: a year ends, or one that is dated in the
/// future begins to count.
async fn whole_again_from(
    work: &mut Work,
    user: i32,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, Failure> {
    let ahead = work.first_viewing_after(user, window(now).1).await?;
    let counts_from = ahead.map(|at| at - TimeDelta::days(CLOCK_SLACK_DAYS));
    let first = [counts_from, year::next_end(now)].into_iter().flatten();
    Ok(first.min().unwrap_or(now))
}

/// Pictures again the badges of the years that ended since the last look: one given by hand before
/// that lacks its last days.
async fn picture_ended_years(
    work: &mut Work,
    (user, last): (i32, Option<Evaluation>),
    (held, now): (&Held, DateTime<Utc>),
) -> Result<(), Failure> {
    for (code, _, year) in held.keys() {
        let is_new = year::end_of(*year)
            .is_some_and(|end| end <= now && last.is_none_or(|last| last.evaluated_at < end));
        if *code == YEAR.code && is_new {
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

/// Those of a badge that there is; another version of the server may have given others.
async fn held(work: &mut Work, user: i32) -> Result<Held, Failure> {
    let rows = work.held_badges(user).await?.into_iter();
    let known = rows.filter_map(|row| {
        let badge = by_code(&row.code)?;
        Some(((badge.code, row.title_id, row.tier), row))
    });
    Ok(known.collect())
}

/// The levels that are complete and never were before.
async fn newly_complete(
    work: &mut Work,
    (user, held): (i32, &Held),
    (found, now): (&Found, DateTime<Utc>),
) -> Result<Vec<Completed>, Failure> {
    let new = found.awards.iter().map(Award::key);
    let mut best = complete::best(held.keys().copied().chain(new));
    if let Some(titles) = &found.titles {
        best.retain(|(_, title), _| titles.contains(title));
    }
    let (looked_at, today) = ((user, found.titles.as_deref()), now.date_naive());
    let mut complete = complete::settle(work, looked_at, (&best, &found.viewings), today).await?;
    complete.retain(|one| {
        let level = held.get(&(one.badge.code, Some(one.title_id), one.tier));
        level.is_none_or(|level| !level.was_complete)
    });
    Ok(complete)
}

/// Gives and tells what an evaluation found, and keeps the days and the places of the levels right.
async fn give(
    work: &mut Work,
    (owner, held): (&Owner, &Held),
    (found, now): (&Found, DateTime<Utc>),
) -> Result<Vec<Award>, Failure> {
    let complete = newly_complete(work, (owner.id, held), (found, now)).await?;
    let (mut new, mut earlier) = (Vec::new(), Vec::new());
    for award in &found.awards {
        match held.get(&award.key()) {
            None => new.push(*award),
            // With more of the history, it was reached before.
            Some(level) if award.earned_at < level.earned_at && !award.badge.is_year() => {
                earlier.push(award.stored());
            }
            Some(_) => {}
        }
    }
    work.date_badges_back(owner.id, &earlier).await?;
    let mut best = HashMap::new();
    for (code, title, tier) in held.keys().copied().chain(new.iter().map(Award::key)) {
        let highest = best.entry((code, title)).or_insert(tier);
        *highest = tier.max(*highest);
    }
    let findings = Findings {
        new: &new,
        best: &best,
        complete: &complete,
    };
    let given = telling::give_all(work, owner, findings).await?;
    if !given.is_empty() {
        work.raise_showcase(owner.id, &ranked()).await?;
    }
    let noted = complete.iter();
    let noted: Vec<_> = noted
        .map(|one| (one.badge.code, one.title_id, one.tier))
        .collect();
    if !noted.is_empty() {
        work.note_complete(owner.id, (&noted, now)).await?;
    }
    Ok(given)
}

/// Awards what an account reached and doesn't have, and commits. It holds the account's row, so of
/// two at once the second sees what the first did.
pub(super) async fn evaluate_at(
    database: &Database,
    (user, telling, reading): (i32, Telling, Reading),
    now: DateTime<Utc>,
) -> Result<Vec<Award>, Failure> {
    let mut work = database.begin().await?;
    let Some(mut owner) = Owner::hold(&mut work, user, telling).await? else {
        return Ok(Vec::new());
    };
    let waiting = work.badge_due(user).await?;
    owner.hears_of(waiting);
    let last = work.last_evaluation(user).await?;
    let news = match (reading, last) {
        (Reading::News, Some(last)) => {
            let due = waiting.map(|waiting| waiting.due);
            news::look(&mut work, (user, due, last), now).await?
        }
        _ => Look::TooLittle,
    };
    let mut held = held(&mut work, user).await?;
    let (found, whole_from) = match news {
        Look::Nothing => return Ok(Vec::new()),
        Look::Enough(found, last) => (found, last.whole_from),
        Look::TooLittle => {
            picture_ended_years(&mut work, (user, last), (&held, now)).await?;
            let whole_from = whole_again_from(&mut work, user, now).await?;
            (whole_history(&mut work, user, now).await?, whole_from)
        }
    };
    let gone = found.gone.iter().copied();
    let gone: Vec<Key> = gone.filter(|key| held.remove(key).is_some()).collect();
    work.take_badges_back(user, &gone).await?;
    work.save_streak(user, found.streak).await?;
    work.save_evaluation(user, whole_from).await?;
    if waiting.is_some() {
        work.settle_badge_due(user).await?;
    }
    let given = give(&mut work, (&owner, &held), (&found, now)).await?;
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

/// Has the badges worked out of whoever brought watches of a title that a catalogue changed since: its
/// episodes often come after the import, and nobody may tap anything afterwards.
async fn look_at_changed_titles(app: &App) -> Result<(), Failure> {
    let most = usize::try_from(CHANGED_AT_ONCE).unwrap_or(usize::MAX);
    loop {
        let (titles, owners) = app.database.look_at_changed_titles(CHANGED_AT_ONCE).await?;
        for user in owners {
            app.watched(user);
        }
        if titles < most {
            return Ok(());
        }
    }
}

/// Has the badges of whoever waited too long worked out, for ever: a server that stopped left them,
/// or this one had too many at once. Also of whoever has more to be found since a title changed.
pub async fn keep_overdue(app: App) {
    loop {
        if let Err(failure) = look_at_changed_titles(&app).await {
            app.database.heal(&failure);
            tracing::error!("whose titles changed can't be read: {failure}");
        }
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

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.256358
+ Revised: 	2026/12/29 18:33:54.700557
*/

//! Badges: the catalogue, the caller's shelf and cards, another's shelf, and the two premium
//! extras, progress and showcase.

mod award;
mod catalog;
mod complete;
mod days;
mod early;
mod live;
mod news;
mod shelf;
mod telling;
mod texts;
mod year;

#[cfg(test)]
mod ladder_tests;

pub use award::{Award, Telling, after_watch, evaluate, keep_overdue};
pub use catalog::Badge;
pub(crate) use days::streak_days;

use std::collections::HashSet;

use axum::http::StatusCode;
use chrono::{NaiveDate, TimeDelta, Utc};
use renar_api_shared::{Answer, ApiError, Asked, Call, List, Whole, json};
use renar_platform_database::social::Standing;
use renar_platform_database::{Account, Work};
use serde::Serialize;

use crate::premium::{Perk, require_perk};
use shelf::{Earned, Mine, Order, SHOWCASE_MAX, StreakNow};

const SEEN_MAX: usize = 500;
const SWITCHED_OFF: &str = "This premium feature is currently disabled";
const ONLY_ONCE: &str = "A badge can be in the showcase only once";
const ONLY_EARNED: &str = "The showcase can only have badges you earned";

#[derive(Serialize)]
struct Kind {
    code: &'static str,
    subject: &'static str,
    thresholds: &'static [i32],
    days: &'static [i32],
}

#[derive(Serialize)]
struct Shelf<B> {
    badges: Vec<B>,
    streak: StreakNow,
}

#[derive(Serialize)]
struct Seen {
    marked: usize,
    ignored: usize,
}

fn ids() -> List<Whole> {
    List::counted(Whole::between(1, i32::MAX.into()), (0, SEEN_MAX))
}

fn narrowed(ids: Vec<i64>) -> Vec<i32> {
    ids.into_iter()
        .filter_map(|id| i32::try_from(id).ok())
        .collect()
}

/// Today on a clock so many minutes ahead of UTC; in UTC when nobody says.
fn day_there(offset: Option<i32>) -> NaiveDate {
    let ahead = TimeDelta::minutes(offset.unwrap_or_default().into());
    (Utc::now() + ahead).date_naive()
}

/// Today on the caller's clock; UTC when their app sends none.
fn today(asked: &Asked) -> NaiveDate {
    asked.own_day(Utc::now())
}

/// Every badge that can be earned, with the levels everybody may know of. Public.
pub(crate) async fn badge_catalog(_call: Call) -> Answer {
    let kinds = catalog::CATALOG.iter().map(|badge| {
        let (thresholds, days) = badge.shown();
        Kind {
            code: badge.code,
            subject: badge.subject,
            thresholds,
            days,
        }
    });
    json(StatusCode::OK, &kinds.collect::<Vec<_>>())
}

/// The order of an owner's shelf: what they chose to show first counts while they are premium.
fn order(call: &Call, owner: &Account) -> Order {
    if owner.is_premium(Utc::now()) && call.app.site().perks.badge_showcase {
        Order::Showcased
    } else {
        Order::Newest
    }
}

async fn own_shelf(call: &Call, work: &mut Work, account: &Account) -> Answer {
    let badges = shelf::shelf(work, (account.id, order(call, account)), account.id).await?;
    let streak = shelf::streak_of(work, account.id, today(&call.asked)).await?;
    json(StatusCode::OK, &Shelf { badges, streak })
}

/// The caller's shelf.
pub(crate) async fn mine(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    own_shelf(&call, &mut work, &account).await
}

/// The badges whose card the app still has to show, in the order earned.
pub(crate) async fn unseen(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut waiting =
        shelf::shelf(&mut work, (account.id, order(&call, &account)), account.id).await?;
    waiting.retain(Mine::is_waiting);
    waiting.sort_by_key(|mine| (mine.badge.at, mine.badge.id));
    json(StatusCode::OK, &waiting)
}

/// Marks the caller's own badges among those sent as shown.
pub(crate) async fn mark_seen(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let asked = narrowed(fields.required("ids", &ids()));
    fields.finish()?;
    let asked: Vec<i32> = asked
        .into_iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let own = work.own_badges(account.id, &asked).await?;
    work.see_badges(&own, Utc::now()).await?;
    work.commit().await?;
    let marked = own.len();
    let ignored = asked.len() - marked;
    json(StatusCode::OK, &Seen { marked, ignored })
}

/// How far the caller is with each badge.
pub(crate) async fn progress(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let perk = Perk {
        is_on: call.app.site().perks.badge_progress,
        switched_off: SWITCHED_OFF,
    };
    require_perk(&account, &perk)?;
    let progress = shelf::progress(&mut work, account.id, today(&call.asked)).await?;
    json(StatusCode::OK, &progress)
}

/// Replaces the badges shown first, in order; an empty list clears them.
async fn save_showcase(work: &mut Work, user: i32, chosen: &[i32]) -> Result<(), ApiError> {
    let refused = |reason| ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, reason);
    let distinct: HashSet<_> = chosen.iter().collect();
    if distinct.len() != chosen.len() {
        return Err(refused(ONLY_ONCE));
    }
    // Held, so two saves at once take turns instead of colliding on a place.
    work.hold_badge_owner(user).await?;
    if work.own_badges(user, chosen).await?.len() != chosen.len() {
        return Err(refused(ONLY_EARNED));
    }
    Ok(work.set_showcase(user, chosen).await?)
}

/// Answers with the shelf as it is afterwards.
pub(crate) async fn set_showcase(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let perk = Perk {
        is_on: call.app.site().perks.badge_showcase,
        switched_off: SWITCHED_OFF,
    };
    require_perk(&account, &perk)?;
    let mut fields = sent.fields();
    let chosen = List::counted(Whole::between(1, i32::MAX.into()), (0, SHOWCASE_MAX));
    let chosen = narrowed(fields.required("badge_ids", &chosen));
    fields.finish()?;
    save_showcase(&mut work, account.id, &chosen).await?;
    work.commit().await?;
    let mut work = call.app.database.begin().await?;
    own_shelf(&call, &mut work, &account).await
}

/// The account whose profile is asked for, unless it isn't there or a block stands between the
/// two (both the same 404, so a block can't be found out by trying). A suspended one is told so.
async fn visible(work: &mut Work, (user, reader): (i32, i32)) -> Result<Account, ApiError> {
    let not_found = || ApiError::Refused(StatusCode::NOT_FOUND, "User not found");
    match work.standing(reader, user).await? {
        Standing::Shown => work.account(user).await?.ok_or_else(not_found),
        Standing::Missing => Err(not_found()),
        Standing::Suspended => {
            let reason = "This account is suspended";
            Err(ApiError::Refused(StatusCode::GONE, reason))
        }
    }
}

/// The shelf of anyone whose profile the caller may see. Whether their streak goes on is told by their
/// own clock, as far as their newest watch says what that is, so that every reader sees the same.
pub(crate) async fn of_user(call: Call) -> Answer {
    let (mut work, reader) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let user = path.required("user_id", &Whole::between(1, i32::MAX.into()));
    path.finish()?;
    let user = i32::try_from(user).unwrap_or_default();
    let owner = visible(&mut work, (user, reader.id)).await?;
    let badges = shelf::shelf(&mut work, (owner.id, order(&call, &owner)), reader.id).await?;
    let badges: Vec<Earned> = badges.into_iter().map(|mine| mine.badge).collect();
    let there = work.newest_clock(owner.id).await?;
    let there = day_there(there.map(i32::from));
    let streak = shelf::streak_of(&mut work, owner.id, there).await?;
    json(StatusCode::OK, &Shelf { badges, streak })
}

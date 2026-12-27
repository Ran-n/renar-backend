/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 14:47:16.016667
+ Revised: 	2026/12/27 16:49:16.895050
*/

//! `GET /badges/streak/days`: the days behind the daily streak, a month at a time. The diary has neither the
//! rewatches nor what was only started, which count too.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use renar_api_shared::{Answer, ApiError, Call, Day, Whole, json};
use renar_platform_database::library::WatchedAt;
use renar_platform_database::{Failure, Work};
use serde::Serialize;

use super::award::possible_taps;
use super::live::streak_day;

/// Fourteen hours either way, in minutes.
const FURTHEST_OFFSET: i64 = 840;
/// Six weeks, the most a month takes on a calendar.
const MOST_DAYS: i64 = 42;
const TOO_LONG: &str = "`from` and `to` must be in order and at most 42 days";

/// The days asked for, both included, and the clock of a watch that has none.
#[derive(Clone, Copy)]
struct Span {
    from: NaiveDate,
    to: NaiveDate,
    offset: i32,
}

/// A day with something on it.
#[derive(Serialize)]
struct Marked {
    day: NaiveDate,
    /// The lines the diary has on it.
    watched: u32,
    /// Whether it counts for the streak.
    counts: bool,
}

#[derive(Serialize)]
struct History {
    /// Whether anything was watched before `from`.
    earlier: bool,
    days: Vec<Marked>,
}

impl Span {
    fn read(call: &Call) -> Result<Self, ApiError> {
        let mut query = call.query();
        let from = query.required("from", &Day);
        let to = query.required("to", &Day);
        let bounds = Whole::between(-FURTHEST_OFFSET, FURTHEST_OFFSET);
        let offset = query.or("utc_offset", &bounds, 0);
        query.finish()?;
        if !(0..MOST_DAYS).contains(&(to - from).num_days()) {
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return Err(ApiError::Refused(status, TOO_LONG));
        }
        let offset = i32::try_from(offset).unwrap_or_default();
        Ok(Self { from, to, offset })
    }

    fn has(&self, day: NaiveDate) -> bool {
        (self.from..=self.to).contains(&day)
    }

    /// The midnight that opens it, as if in UTC.
    fn opening(&self) -> DateTime<Utc> {
        self.from.and_time(NaiveTime::MIN).and_utc()
    }

    /// From when to when a moment can be within it, on whatever clock.
    fn moments(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        let closing = self.to.and_time(NaiveTime::MIN).and_utc() + TimeDelta::days(2);
        (self.opening() - TimeDelta::days(1), closing)
    }

    fn day(&self, line: WatchedAt) -> NaiveDate {
        let ahead = line.offset.map_or(self.offset, i32::from);
        (line.at + TimeDelta::minutes(ahead.into())).date_naive()
    }
}

/// The days of a span with something on them, in order. A tap counts by the streak's own rule, so
/// the two never disagree.
async fn marked(work: &mut Work, (user, span): (i32, Span)) -> Result<Vec<Marked>, Failure> {
    let (from, until) = span.moments();
    let mut days: BTreeMap<NaiveDate, (u32, bool)> = BTreeMap::new();
    for line in work.logged_moments(user, (from, until)).await? {
        days.entry(span.day(line)).or_default().0 += 1;
    }
    let (first, last) = possible_taps();
    let taps = (from.max(first), until.min(last));
    for tap in work.tapped_moments(user, taps).await? {
        days.entry(streak_day(tap.at, tap.offset)).or_default().1 = true;
    }
    let days = days.into_iter().filter(|(day, _)| span.has(*day));
    let marked = |(day, (watched, counts))| Marked {
        day,
        watched,
        counts,
    };
    Ok(days.map(marked).collect())
}

/// `utc_offset` (minutes east of UTC) is the caller's clock for watches that carry none, as in the
/// diary. For the streak those are UTC's, as when it is worked out.
pub async fn streak_days(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let span = Span::read(&call)?;
    let before = (span.opening(), span.offset);
    let earlier = work.watched_before(account.id, before).await?;
    let days = marked(&mut work, (account.id, span)).await?;
    json(StatusCode::OK, &History { earlier, days })
}

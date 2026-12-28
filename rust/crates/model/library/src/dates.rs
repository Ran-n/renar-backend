/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.113296
+ Revised: 	2026/12/28 08:29:11.938868
*/

//! Which date a watch may have. Air dates don't matter here: a premiere can be watched before it
//! airs.

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};

/// Phone clocks drift: a date a few minutes ahead of the server is taken.
const AHEAD: TimeDelta = TimeDelta::minutes(5);

/// Whether a moment is still to come, as `now` sees it, further off than clocks drift.
#[must_use]
pub fn is_ahead(at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    at > now + AHEAD
}

/// The day it is at a moment on a clock so many minutes ahead of UTC, or the day in UTC if that is later.
/// An episode is out from its day on by this one.
#[must_use]
pub fn latest_day(at: DateTime<Utc>, offset: Option<i32>) -> NaiveDate {
    let ahead = offset.unwrap_or_default().max(0);
    (at + TimeDelta::minutes(ahead.into())).date_naive()
}

/// Whether something can have been watched at a moment, as `now` sees it.
///
/// # Errors
///
/// Why it can't: before 1900, or in the future.
pub fn check_watched_at(at: DateTime<Utc>, now: DateTime<Utc>) -> Result<(), &'static str> {
    let earliest = Utc.with_ymd_and_hms(1900, 1, 1, 0, 0, 0).single();
    if earliest.is_some_and(|earliest| at < earliest) {
        return Err("watched_at is before 1900");
    }
    if is_ahead(at, now) {
        return Err("watched_at is more than 5 minutes ahead of the server");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone, Utc};

    use super::{check_watched_at, latest_day};

    #[test]
    fn a_watch_is_from_1900_to_a_little_after_now() {
        let now = Utc.with_ymd_and_hms(2026, 5, 1, 12, 0, 0).unwrap();
        let first = Utc.with_ymd_and_hms(1900, 1, 1, 0, 0, 0).unwrap();
        for at in [first, now, now + TimeDelta::minutes(5)] {
            assert_eq!(check_watched_at(at, now), Ok(()), "{at}");
        }
        let before = check_watched_at(first - TimeDelta::seconds(1), now);
        assert_eq!(before, Err("watched_at is before 1900"));
        let ahead = check_watched_at(now + TimeDelta::seconds(301), now);
        assert!(ahead.is_err_and(|why| why.contains("ahead")));
    }

    #[test]
    fn the_later_of_two_days_counts() {
        let late = Utc.with_ymd_and_hms(2026, 5, 1, 23, 0, 0).unwrap();
        let days = [None, Some(-720), Some(59), Some(60)].map(|offset| latest_day(late, offset));
        let [first, next] = [1, 2].map(|day| chrono::NaiveDate::from_ymd_opt(2026, 5, day));
        assert_eq!(days.map(Some), [first, first, first, next]);
    }
}

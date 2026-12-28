/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.113296
+ Revised: 	2026/12/28 04:21:24.321442
*/

//! Which date a watch may have. Air dates don't matter here: a premiere can be watched before it
//! airs.

use chrono::{DateTime, TimeDelta, TimeZone, Utc};

/// Phone clocks drift: a date a few minutes ahead of the server is taken.
const AHEAD: TimeDelta = TimeDelta::minutes(5);

/// Whether a moment is still to come, as `now` sees it, further off than clocks drift.
#[must_use]
pub fn is_ahead(at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    at > now + AHEAD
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

    use super::check_watched_at;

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
}

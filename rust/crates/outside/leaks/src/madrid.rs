/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 17:16:36.426774
+ Revised: 	2026/12/29 17:45:09.913229
*/

//! The clock of `OpenSubtitles`: it writes the time of Madrid and calls it UTC (`Z`), as uploads whose real
//! moment is known showed.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Utc};

const WINTER: TimeDelta = TimeDelta::hours(1);
const SUMMER: TimeDelta = TimeDelta::hours(2);

/// When the clocks of the European Union change in a month: the last Sunday, at 01:00 UTC.
fn change(year: i32, month: u32) -> Option<NaiveDateTime> {
    let last = NaiveDate::from_ymd_opt(year, month, 31)?;
    let sunday = last - Days::new(last.weekday().num_days_from_sunday().into());
    Some(sunday.and_time(NaiveTime::MIN) + TimeDelta::hours(1))
}

/// The moment at which it is this time in Madrid. Of an hour that comes twice, the first.
fn moment(local: NaiveDateTime) -> DateTime<Utc> {
    let summer_time = local - SUMMER;
    let year = local.year();
    let is_it = change(year, 3).is_some_and(|begins| begins <= summer_time)
        && change(year, 10).is_some_and(|ends| summer_time < ends);
    let at = if is_it { summer_time } else { local - WINTER };
    at.and_utc()
}

/// The moment of a date as it writes them. One with another offset than `Z` is taken at its word.
pub fn read(written: &str) -> Option<DateTime<Utc>> {
    let given = DateTime::parse_from_rfc3339(written).ok()?;
    if given.offset().local_minus_utc() == 0 {
        Some(moment(given.naive_local()))
    } else {
        Some(given.with_timezone(&Utc))
    }
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn a_date_is_the_time_of_madrid() {
        for (written, meant) in [
            ("2026-12-29T00:30:00Z", "2026-12-28T23:30:00Z"),
            ("2026-07-10T01:00:00Z", "2026-07-09T23:00:00Z"),
            // The clocks go forward at 02:00 and back at 03:00 there.
            ("2026-03-29T01:59:59Z", "2026-03-29T00:59:59Z"),
            ("2026-03-29T03:00:00Z", "2026-03-29T01:00:00Z"),
            ("2026-10-25T01:59:59Z", "2026-10-24T23:59:59Z"),
            ("2026-10-25T03:00:00Z", "2026-10-25T02:00:00Z"),
            ("2026-01-01T00:30:00Z", "2025-12-31T23:30:00Z"),
            ("2026-07-10T01:00:00+05:00", "2026-07-09T20:00:00Z"),
        ] {
            assert_eq!(read(written), meant.parse().ok(), "{written}");
        }
        assert_eq!(read("yesterday"), None);
    }
}

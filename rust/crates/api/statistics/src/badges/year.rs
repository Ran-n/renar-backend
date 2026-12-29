/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 14:52:27.710177
+ Revised: 	2026/12/29 17:07:24.155971
*/

//! The badge of a whole year: given once the year is over to whoever tapped a watch in every one of
//! its months. Its tier is the year itself. Nothing here reads anything.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use renar_platform_database::statistics::Viewing;

use super::award::Award;
use super::catalog::{Basis, Source, YEAR};
use super::live::{Step, Tally, local_day, taps};

/// The hours after midnight UTC until the year is over everywhere.
const LAST_ZONE_HOURS: i64 = 12;

/// When the first watch of each month was tapped, by year. The watches come oldest first.
fn months(watches: &[Viewing]) -> HashMap<i32, Vec<DateTime<Utc>>> {
    let mut firsts: HashMap<(i32, u32), DateTime<Utc>> = HashMap::new();
    for watch in taps(watches) {
        let day = local_day(watch);
        firsts.entry((day.year(), day.month())).or_insert(watch.at);
    }
    let mut years: HashMap<i32, Vec<DateTime<Utc>>> = HashMap::new();
    for ((year, _), at) in firsts {
        years.entry(year).or_default().push(at);
    }
    for firsts in years.values_mut() {
        firsts.sort_unstable();
    }
    years
}

/// The next moment a year is over everywhere: what the watches there are can earn changes then.
pub fn next_end(now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let ends = [now.year() - 1, now.year()].map(end_of);
    ends.into_iter().flatten().find(|end| *end > now)
}

/// The moment `year` is over everywhere.
pub fn end_of(year: i32) -> Option<DateTime<Utc>> {
    let next = NaiveDate::from_ymd_opt(year.checked_add(1)?, 1, 1)?;
    Some(next.and_hms_opt(0, 0, 0)?.and_utc() + TimeDelta::hours(LAST_ZONE_HOURS))
}

/// The months with a tap.
pub const MONTHS: Basis = Basis {
    days: None,
    source: Source::Taps,
};

/// How far someone is with the badge of the year it is now.
pub fn so_far(watches: &[Viewing], now: DateTime<Utc>) -> Tally {
    let firsts = months(watches).remove(&now.year()).unwrap_or_default();
    let steps = firsts.into_iter().map(|at| Step {
        at,
        is_tapped: true,
    });
    Tally {
        badge: &YEAR,
        title_id: None,
        counts: vec![(MONTHS, steps.collect())],
    }
}

/// The badge of each year that is over and had enough months, oldest first.
pub fn earned(watches: &[Viewing], now: DateTime<Utc>) -> Vec<Award> {
    let is_enough = |count: usize| {
        YEAR.thresholds
            .iter()
            .all(|needed| i32::try_from(count).is_ok_and(|count| count >= *needed))
    };
    let years = months(watches).into_iter();
    let whole = years.filter(|(_, firsts)| is_enough(firsts.len()));
    let mut awards: Vec<_> = whole
        .filter_map(|(year, _)| {
            Some(Award {
                badge: &YEAR,
                title_id: None,
                tier: year,
                earned_at: end_of(year).filter(|end| *end <= now)?,
                is_tapped: true,
            })
        })
        .collect();
    awards.sort_unstable_by_key(|award| award.tier);
    awards
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeDelta, Utc};
    use renar_platform_database::statistics::Viewing;

    use super::{MONTHS, earned, next_end, so_far};

    fn moment(text: &str) -> DateTime<Utc> {
        text.parse().expect("a moment")
    }

    /// A film tapped on the 15th of each of the first `months` months of 2026.
    fn year(months: u32) -> Vec<Viewing> {
        let tapped = |month| Viewing {
            title_id: 1,
            season: None,
            episode: None,
            at: moment(&format!("2026-{month:02}-15T20:00:00Z")),
            offset: None,
            is_tapped: true,
            air_date: None,
            leaked_at: None,
            is_false_leak: false,
        };
        (1..=months).map(tapped).collect()
    }

    #[test]
    fn all_twelve_months_earn_the_year_once_it_is_over_everywhere() {
        let over = moment("2027-01-01T12:00:00Z");
        let given = earned(&year(12), over);
        assert_eq!(
            given
                .iter()
                .map(|award| (award.tier, award.earned_at))
                .collect::<Vec<_>>(),
            [(2026, over)]
        );
        assert!(earned(&year(11), over).is_empty(), "eleven months");
        let before = over - TimeDelta::seconds(1);
        assert!(earned(&year(12), before).is_empty(), "still 2026 somewhere");
    }

    #[test]
    fn a_year_that_isnt_over_everywhere_is_the_next_to_end() {
        for (now, end) in [
            ("2026-12-27T12:00:00Z", "2027-01-01T12:00:00Z"),
            ("2027-01-01T11:59:59Z", "2027-01-01T12:00:00Z"),
            ("2027-01-01T12:00:00Z", "2028-01-01T12:00:00Z"),
        ] {
            assert_eq!(next_end(moment(now)), Some(moment(end)), "{now}");
        }
    }

    #[test]
    fn a_month_is_the_watchers_own_and_counts_once() {
        let mut watches = year(9);
        let last = Viewing {
            at: moment("2026-09-30T23:30:00Z"),
            ..watches[8]
        };
        watches.push(last);
        let now = moment("2026-12-27T12:00:00Z");
        assert_eq!(so_far(&watches, now).steps(MONTHS).len(), 9);
        watches[9].offset = Some(60);
        assert_eq!(
            so_far(&watches, now).steps(MONTHS).len(),
            10,
            "October in Madrid"
        );
        let next = moment("2027-01-02T12:00:00Z");
        assert!(
            so_far(&watches, next).steps(MONTHS).is_empty(),
            "a new year"
        );
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.126543
+ Revised: 	2026/12/25 17:24:59.677581
*/

//! Runs of consecutive days, for the daily-streak badge and the statistics page. Which days count
//! is the caller's choice.

use std::collections::BTreeSet;

use chrono::NaiveDate;

/// The run that ends on the latest day, and the longest one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// The latest day.
    pub last_day: NaiveDate,
    /// The days in a row up to it.
    pub days: i32,
    /// The longest run.
    pub longest: i32,
}

impl Run {
    /// The days in a row as of `today`: alive until the end of the day after the last one.
    #[must_use]
    pub fn current(&self, today: NaiveDate) -> i32 {
        if (today - self.last_day).num_days() <= 1 {
            self.days
        } else {
            0
        }
    }
}

/// Each distinct day in order, with the length of the run it ends.
pub fn run_lengths(days: impl IntoIterator<Item = NaiveDate>) -> Vec<(NaiveDate, i32)> {
    let distinct: BTreeSet<NaiveDate> = days.into_iter().collect();
    let mut lengths: Vec<(NaiveDate, i32)> = Vec::with_capacity(distinct.len());
    for day in distinct {
        let goes_on = lengths
            .last()
            .filter(|(before, _)| (day - *before).num_days() == 1);
        let length = goes_on.map_or(1, |(_, length)| length + 1);
        lengths.push((day, length));
    }
    lengths
}

/// The latest run and the longest one; `None` without a single day.
pub fn last_run(days: impl IntoIterator<Item = NaiveDate>) -> Option<Run> {
    let lengths = run_lengths(days);
    let (last_day, days) = *lengths.last()?;
    let longest = lengths.iter().map(|(_, length)| *length).max()?;
    Some(Run {
        last_day,
        days,
        longest,
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::last_run;

    fn day(number: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2019, 3, number).expect("a day")
    }

    #[test]
    fn a_run_lives_until_the_day_after_its_last() {
        let run = last_run([day(9), day(1), day(2), day(3), day(2), day(8)]).expect("a run");
        assert_eq!((run.days, run.longest), (2, 3));
        assert_eq!([9, 10, 11].map(|today| run.current(day(today))), [2, 2, 0]);
        assert_eq!(last_run([]), None);
    }
}

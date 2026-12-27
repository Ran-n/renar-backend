/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.542932
+ Revised: 	2026/12/25 17:24:58.804507
*/

//! Every badge there is: its code, what it is about, and the count each of its tiers needs.

use serde::Serialize;

/// The daily streak's first milestones, in days; after them every full year, without end.
const STREAK_MILESTONES: [i32; 3] = [7, 30, 100];
const DAYS_PER_YEAR: i32 = 365;

/// One badge. The daily streak has no thresholds of its own: its tiers are its milestones. The tier of a whole year is
/// the year, and its threshold the months it needs.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Badge {
    /// Its name in the database and in answers.
    pub code: &'static str,
    /// What one award is about: `title` or `none`.
    pub subject: &'static str,
    /// The count each tier needs, bronze first.
    pub thresholds: &'static [i32],
}

const fn badge(code: &'static str, subject: &'static str, thresholds: &'static [i32]) -> Badge {
    Badge {
        code,
        subject,
        thresholds,
    }
}

pub const ON_AIR: Badge = badge("on_air", "title", &[5, 10, 20]);
pub const BINGE: Badge = badge("binge", "title", &[5, 10, 20]);
pub const PREMIERE_NIGHT: Badge = badge("premiere_night", "none", &[1, 5, 10]);
pub const FINALE: Badge = badge("finale", "none", &[1, 5, 10]);
pub const DAILY_STREAK: Badge = badge("daily_streak", "none", &[]);
pub const YEAR: Badge = badge("year", "none", &[10]);

/// All of them, in the order they are told.
pub const CATALOG: [Badge; 6] = [ON_AIR, BINGE, PREMIERE_NIGHT, FINALE, DAILY_STREAK, YEAR];

/// The badge of a code.
pub fn by_code(code: &str) -> Option<&'static Badge> {
    CATALOG.iter().find(|badge| badge.code == code)
}

/// The days of the streak's milestones, without end.
pub fn streak_milestones() -> impl Iterator<Item = i32> {
    let years = (1..).map(|year: i32| year.saturating_mul(DAYS_PER_YEAR));
    STREAK_MILESTONES.into_iter().chain(years)
}

impl Badge {
    /// Whether it is the daily streak.
    pub(super) fn is_streak(&self) -> bool {
        self.thresholds.is_empty()
    }

    /// Whether it is the one of a whole year.
    pub(super) fn is_year(&self) -> bool {
        self.code == YEAR.code
    }

    /// The thresholds as the catalogue of the apps shows them.
    pub(super) fn shown_thresholds(&self) -> &'static [i32] {
        if self.is_streak() {
            &STREAK_MILESTONES
        } else {
            self.thresholds
        }
    }

    /// Each tier and the count it needs, lowest first; without end for the streak. A year has none: no count reaches one,
    /// it has to end.
    pub(super) fn steps(&self) -> Box<dyn Iterator<Item = (i32, usize)> + Send> {
        let count = |days| usize::try_from(days).unwrap_or(usize::MAX);
        if self.is_streak() {
            Box::new(streak_milestones().map(move |days| (days, count(days))))
        } else if self.is_year() {
            Box::new(std::iter::empty())
        } else {
            let tiers = (1..).zip(self.thresholds);
            Box::new(tiers.map(move |(tier, needed)| (tier, count(*needed))))
        }
    }

    /// The count that earned a tier; `None` for a tier it doesn't have.
    pub(super) fn needed(&self, tier: i32) -> Option<i32> {
        if self.is_streak() {
            return Some(tier);
        }
        if self.is_year() {
            return self.thresholds.first().copied();
        }
        let place = usize::try_from(tier.checked_sub(1)?).ok()?;
        self.thresholds.get(place).copied()
    }

    /// Whether earning a tier shows the full-screen card. A bronze that has a silver after it is
    /// told only by its notification.
    pub(super) fn opens_card(&self, tier: i32) -> bool {
        self.is_streak() || self.thresholds.len() == 1 || tier > 1
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{BINGE, CATALOG, DAILY_STREAK, YEAR};

    #[test]
    fn every_code_is_its_own_and_the_streak_goes_on() {
        let codes: HashSet<_> = CATALOG.iter().map(|badge| badge.code).collect();
        assert_eq!(codes.len(), CATALOG.len());
        let tiers: Vec<_> = DAILY_STREAK.steps().take(5).map(|(tier, _)| tier).collect();
        assert_eq!(tiers, [7, 30, 100, 365, 730]);
        assert_eq!(
            [0, 1, 3, 4].map(|tier| BINGE.needed(tier)),
            [None, Some(5), Some(20), None]
        );
        assert_eq!([1, 2].map(|tier| BINGE.opens_card(tier)), [false, true]);
        assert_eq!((YEAR.needed(2026), YEAR.steps().count()), (Some(10), 0));
        assert!(YEAR.opens_card(2026));
    }
}

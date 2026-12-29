/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:27:25.987929
+ Revised: 	2026/12/29 17:07:27.316852
*/

//! The schema's history: the baseline, and every change since.

use crate::BASELINE;

/// The change in the file of this name.
macro_rules! migration {
    ($name:literal) => {
        Migration {
            revision: $name,
            statements: include_str!(concat!("../../migrations/", $name, ".sql")),
        }
    };
}

/// Every change since the baseline, oldest first. To make one, see "To change the schema" in
/// `docs/rust-server.md`.
const MIGRATIONS: &[Migration] = &[
    migration!("0001_ranking_index"),
    migration!("0002_name_search"),
    migration!("0003_title_trackers"),
    migration!("0004_shared_out_changes"),
    migration!("0005_year_badge_titles"),
    migration!("0006_badge_dues"),
    migration!("0007_watch_days"),
    migration!("0008_account_keys"),
    migration!("0009_late_seasons"),
    migration!("0010_large_numbers"),
    migration!("0011_statements_not_rows"),
    migration!("0012_follow_counts"),
    migration!("0013_what_was_done"),
    migration!("0014_former_names"),
    migration!("0015_bans_codes_sessions"),
    migration!("0016_translated_names"),
    migration!("0017_fresh_statistics"),
    migration!("0018_books_put_off"),
    migration!("0019_one_code_to_move"),
    migration!("0020_badge_ladder"),
    migration!("0021_leaked_episodes"),
];

/// A change of the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    /// Its name in the version table, at most 32 characters.
    pub revision: &'static str,
    /// What it does. It has no `BEGIN` or `COMMIT`: all the changes that a database lacks are made
    /// in one transaction.
    pub statements: &'static str,
}

/// A history that begins at the baseline.
#[derive(Debug, Clone, Copy)]
pub struct History<'a>(&'a [Migration]);

impl History<'static> {
    /// The one of this program.
    pub const OURS: Self = Self(MIGRATIONS);
}

impl<'a> History<'a> {
    /// One with these changes, oldest first.
    #[must_use]
    pub const fn of(migrations: &'a [Migration]) -> Self {
        Self(migrations)
    }

    /// The changes since the baseline, oldest first.
    #[must_use]
    pub const fn changes(&self) -> &'a [Migration] {
        self.0
    }

    /// The newest revision: what a server with this history needs.
    #[must_use]
    pub fn newest(&self) -> &'static str {
        self.0.last().map_or(BASELINE, |last| last.revision)
    }

    /// Every revision that a database can be brought up to date from, oldest first.
    pub fn revisions(&self) -> impl Iterator<Item = &'static str> {
        let later = self.0.iter().map(|migration| migration.revision);
        std::iter::once(BASELINE).chain(later)
    }

    /// The changes that a database at this revision lacks; none when it isn't in this history.
    pub(crate) fn after(&self, revision: &str) -> Option<&'a [Migration]> {
        let place = self.revisions().position(|known| known == revision)?;
        self.0.get(place..)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn a_database_lacks_what_came_after_its_revision() {
        let change = |revision| Migration {
            revision,
            statements: "",
        };
        let two = [change("one"), change("two")];
        let history = History::of(&two);
        assert_eq!(history.after(BASELINE), Some(two.as_slice()));
        assert_eq!(history.after("one"), two.get(1..));
        assert_eq!(history.after("two"), Some([].as_slice()));
        assert_eq!(history.after("three"), None);
        assert_eq!(
            (history.newest(), History::of(&[]).newest()),
            ("two", BASELINE)
        );
    }

    /// One transaction holds them all, or a failure would leave the half of them.
    #[test]
    fn no_change_ends_the_transaction_it_is_in() {
        let mut seen = HashSet::from([BASELINE]);
        for Migration {
            revision,
            statements,
        } in MIGRATIONS
        {
            assert!(revision.len() <= 32 && seen.insert(revision), "{revision}");
            let words = statements.to_uppercase();
            let words: Vec<&str> = words.split(|sign: char| !sign.is_alphanumeric()).collect();
            for word in ["COMMIT", "ROLLBACK", "CONCURRENTLY", "VACUUM"] {
                assert!(!words.contains(&word), "{revision} says {word}");
            }
        }
    }
}

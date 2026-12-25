/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:27:25.987929
+ Revised: 	2026/12/26 00:27:25.987929
*/

//! The schema's history: the baseline, and every change since.

use crate::BASELINE;

/// Every change since the baseline, oldest first. To make one, see "To change the schema" in
/// `docs/rust-server.md`.
const MIGRATIONS: &[Migration] = &[];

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

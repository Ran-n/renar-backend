/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.794310
+ Revised: 	2026/12/26 03:16:37.417599
*/

//! What an account has already, by all that a row of an export may be known by.

use std::collections::HashMap;

use renar_model_titles::Kind;
use renar_platform_database::transfers::Indexed;

/// The names of a title of an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names<'a> {
    pub kind: Kind,
    pub tmdb_id: Option<i32>,
    pub tvdb_id: Option<i32>,
    /// The key of the name the export has, not the catalogue's: an entry made when no catalogue
    /// knew it goes by that.
    pub key: &'a str,
}

/// An account's entries. A name only tells one apart that has no number: a remake has the name of
/// its original, and taking one for the other would lose it.
#[derive(Debug, Default)]
pub struct Known {
    by_number: HashMap<(Kind, i32), i32>,
    by_tvdb: HashMap<i32, i32>,
    without_number: HashMap<(Kind, String), i32>,
    /// Those without a number at `TheTVDB`: a series found by its name alone has only the other.
    without_tvdb: HashMap<(Kind, String), i32>,
    by_name: HashMap<(Kind, String), i32>,
}

impl Known {
    /// These.
    pub fn of(entries: &[Indexed]) -> Self {
        let mut known = Self::default();
        for entry in entries {
            let (id, named) = (entry.entry_id, (entry.kind, entry.key()));
            if let Some(number) = entry.tmdb_id {
                known.by_number.insert((entry.kind, number), id);
            }
            if let Some(number) = entry.tvdb_id {
                known.by_tvdb.insert(number, id);
            }
            if entry.tmdb_id.is_none() && entry.tvdb_id.is_none() {
                known.without_number.insert(named.clone(), id);
            }
            if entry.tvdb_id.is_none() {
                known.without_tvdb.entry(named.clone()).or_insert(id);
            }
            known.by_name.entry(named).or_insert(id);
        }
        known
    }

    /// The entry of a title that has no number, by its name.
    pub fn without_number(&self, kind: Kind, key: &str) -> Option<i32> {
        self.without_number.get(&(kind, key.to_owned())).copied()
    }

    /// The entry of a row. One the film catalogue doesn't know, or is away for, joins whatever has
    /// its name, unless both have a number at `TheTVDB`: those differ.
    pub fn find(&self, names: Names<'_>) -> Option<i32> {
        let Names { kind, key, .. } = names;
        let numbered = names.tmdb_id.and_then(|id| self.by_number.get(&(kind, id)));
        let by_tvdb = || names.tvdb_id.and_then(|id| self.by_tvdb.get(&id));
        if let Some(entry) = numbered.or_else(by_tvdb) {
            return Some(*entry);
        }
        let alike = if names.tvdb_id.is_some() {
            &self.without_tvdb
        } else {
            &self.by_name
        };
        self.without_number(kind, key).or_else(|| {
            let same = alike.get(&(kind, key.to_owned()));
            same.copied().filter(|_| names.tmdb_id.is_none())
        })
    }
}

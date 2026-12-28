/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.794310
+ Revised: 	2026/12/28 13:19:17.222251
*/

//! What an account has already, by all that a row of an export may be known by.

use std::collections::HashMap;

use renar_model_titles::Kind;
use renar_platform_database::transfers::Indexed;

/// What leads from a name to an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByName {
    /// The name does.
    Alone,
    /// The year has to be the same too: the export has several films of the name.
    WithYear(Option<i32>),
}

/// The names of a title of an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names<'a> {
    pub kind: Kind,
    pub tmdb_id: Option<i32>,
    pub tvdb_id: Option<i32>,
    /// The key of the name the export has, not the catalogue's: an entry made when no catalogue
    /// knew it goes by that.
    pub key: &'a str,
    pub by_name: ByName,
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
    by_year: HashMap<(Kind, String, Option<i32>), i32>,
}

impl Known {
    /// These.
    pub fn of(entries: &[Indexed]) -> Self {
        let mut known = Self::default();
        for entry in entries {
            let (id, named) = (entry.entry_id, (entry.kind, entry.key()));
            let of_year = (entry.kind, entry.key(), entry.year);
            if let Some(number) = entry.tmdb_id {
                known.by_number.insert((entry.kind, number), id);
            }
            if let Some(number) = entry.tvdb_id {
                known.by_tvdb.insert(number, id);
            }
            if entry.tmdb_id.is_none() && entry.tvdb_id.is_none() {
                known.without_number.insert(named.clone(), id);
                known.by_year.insert(of_year.clone(), id);
            }
            if entry.tvdb_id.is_none() {
                known.without_tvdb.entry(named.clone()).or_insert(id);
            }
            known.by_name.entry(named).or_insert(id);
            known.by_year.entry(of_year).or_insert(id);
        }
        known
    }

    /// The entry of a title that has no number, by its name.
    pub fn without_number(&self, (kind, key): (Kind, &str), by_name: ByName) -> Option<i32> {
        let entry = self.without_number.get(&(kind, key.to_owned())).copied()?;
        let is_it = match by_name {
            ByName::Alone => true,
            ByName::WithYear(year) => self.of_year((kind, key), year) == Some(entry),
        };
        is_it.then_some(entry)
    }

    fn of_year(&self, (kind, key): (Kind, &str), year: Option<i32>) -> Option<i32> {
        self.by_year.get(&(kind, key.to_owned(), year)).copied()
    }

    /// The entry of a row. One the film catalogue doesn't know, or is away for, joins whatever has
    /// its name, unless both have a number at `TheTVDB`: those differ.
    pub fn find(&self, names: Names<'_>) -> Option<i32> {
        let Names {
            kind, key, by_name, ..
        } = names;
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
        self.without_number((kind, key), by_name).or_else(|| {
            let same = match by_name {
                ByName::Alone => alike.get(&(kind, key.to_owned())).copied(),
                ByName::WithYear(year) => self.of_year((kind, key), year),
            };
            same.filter(|_| names.tmdb_id.is_none())
        })
    }
}

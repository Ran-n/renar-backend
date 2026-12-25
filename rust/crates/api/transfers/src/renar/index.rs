/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.633501
+ Revised: 	2026/12/25 19:45:12.395504
*/

//! Which entry of an account a row belongs to.

use std::collections::HashMap;

use renar_model_titles::{Kind, title_key};
use renar_platform_database::Title;
use renar_platform_database::transfers::Indexed;

use super::refs::TitleRef;

/// An account's entries by their numbers at the catalogues and by their names. A name alone only
/// tells when one side has no number: a remake has the name of its original, and taking one for
/// the other would lose it.
#[derive(Debug, Default)]
pub struct Index {
    by_number: HashMap<(Kind, i32), i32>,
    by_work: HashMap<String, i32>,
    by_title: HashMap<i32, i32>,
    by_name: HashMap<(Kind, String), i32>,
    without_number: HashMap<(Kind, String), i32>,
}

/// What a title goes by.
struct Names<'a> {
    kind: Kind,
    tmdb_id: Option<i32>,
    work_id: Option<&'a str>,
    key: String,
}

impl Index {
    /// The index of these entries.
    #[must_use]
    pub fn of(entries: &[Indexed]) -> Self {
        let mut index = Self::default();
        for entry in entries {
            let names = Names {
                kind: entry.kind,
                tmdb_id: entry.tmdb_id,
                work_id: entry.work_id.as_deref(),
                key: entry.key(),
            };
            index.insert((entry.entry_id, entry.title_id), names);
        }
        index
    }

    /// Takes a new entry in.
    pub fn add(&mut self, entry: i32, title: &Title) {
        let names = Names {
            kind: title.kind,
            tmdb_id: title.tmdb_id,
            work_id: title.work_id.as_deref(),
            key: title_key(&title.title),
        };
        self.insert((entry, title.id), names);
    }

    fn insert(&mut self, (entry, title): (i32, i32), names: Names<'_>) {
        let name = (names.kind, names.key);
        self.by_title.insert(title, entry);
        if let Some(number) = names.tmdb_id {
            self.by_number.insert((names.kind, number), entry);
        } else if let Some(work) = names.work_id {
            self.by_work.insert(work.to_owned(), entry);
        } else {
            self.without_number.insert(name.clone(), entry);
        }
        self.by_name.insert(name, entry);
    }

    /// The entry of what a row names.
    #[must_use]
    pub fn find(&self, named: &TitleRef, name: &str) -> Option<i32> {
        let key = (named.kind, title_key(name));
        let found = match (&named.work_id, named.tmdb_id) {
            (Some(work), _) => self.by_work.get(work),
            (None, Some(number)) => self.by_number.get(&(named.kind, number)),
            (None, None) => return self.by_name.get(&key).copied(),
        };
        found.or_else(|| self.without_number.get(&key)).copied()
    }

    /// The entry of a title.
    #[must_use]
    pub fn of_title(&self, title: i32) -> Option<i32> {
        self.by_title.get(&title).copied()
    }
}

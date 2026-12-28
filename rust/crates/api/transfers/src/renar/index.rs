/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.633501
+ Revised: 	2026/12/28 08:29:10.421085
*/

//! Which entry of an account a row belongs to.

use std::collections::{HashMap, HashSet};

use renar_model_titles::{Kind, title_key};
use renar_platform_database::Title;
use renar_platform_database::transfers::Indexed;

use super::refs::TitleRef;

/// An account's entries by their numbers at the catalogues and by their names. A name alone only
/// tells when one side has no number: a remake has the name of its original, and taking one for
/// the other would lose it. And it never leads to an entry that another row of the file is about.
#[derive(Debug, Default)]
pub struct Index {
    by_number: HashMap<(Kind, i32), i32>,
    by_tvdb: HashMap<(Kind, i32), i32>,
    by_work: HashMap<String, i32>,
    by_title: HashMap<i32, i32>,
    by_name: HashMap<(Kind, String), Vec<Alike>>,
    /// The entries that rows of the file are about.
    claimed: HashSet<i32>,
    /// The names of the rows that have no number. An entry of such a name is theirs before it is
    /// a numbered row's.
    unnumbered: HashSet<(Kind, String)>,
}

/// An entry of a name, and which numbers it has. In the order in which one is taken for a row that has
/// none: those without any come first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Alike {
    /// A number at the catalogue of its kind.
    has_id: bool,
    has_tvdb: bool,
    entry: i32,
}

/// What a title goes by.
struct Names<'a> {
    kind: Kind,
    tmdb_id: Option<i32>,
    tvdb_id: Option<i32>,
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
                tvdb_id: entry.tvdb_id,
                work_id: entry.work_id.as_deref(),
                key: entry.key(),
            };
            index.insert((entry.entry_id, entry.title_id), names);
        }
        index
    }

    /// Takes a row of the file into account before any is imported: whatever its number leads to is no
    /// other row's.
    pub fn expect(&mut self, named: &TitleRef, name: &str) {
        if let Some(entry) = self.numbered(named) {
            self.claimed.insert(entry);
        } else if !named.has_id() && named.tvdb_id.is_none() {
            self.unnumbered.insert((named.kind, title_key(name)));
        }
    }

    /// Notes that a row went into an entry.
    pub fn claim(&mut self, entry: i32) {
        self.claimed.insert(entry);
    }

    /// Takes a new entry in, which is the row's that it was made for.
    pub fn add(&mut self, entry: i32, title: &Title) {
        let names = Names {
            kind: title.kind,
            tmdb_id: title.tmdb_id,
            tvdb_id: title.tvdb_id,
            work_id: title.work_id.as_deref(),
            key: title_key(&title.title),
        };
        self.insert((entry, title.id), names);
        self.claim(entry);
    }

    fn insert(&mut self, (entry, title): (i32, i32), names: Names<'_>) {
        let kind = names.kind;
        self.by_title.insert(title, entry);
        if let Some(number) = names.tmdb_id {
            self.by_number.insert((kind, number), entry);
        }
        if let Some(number) = names.tvdb_id {
            self.by_tvdb.insert((kind, number), entry);
        }
        if let Some(work) = names.work_id {
            self.by_work.insert(work.to_owned(), entry);
        }
        let alike = Alike {
            has_id: names.tmdb_id.is_some() || names.work_id.is_some(),
            has_tvdb: names.tvdb_id.is_some(),
            entry,
        };
        let same = self.by_name.entry((kind, names.key));
        same.or_default().push(alike);
    }

    /// The entry that a number of a row leads to.
    fn numbered(&self, named: &TitleRef) -> Option<i32> {
        let work = named.work_id.as_ref();
        let work = work.and_then(|work| self.by_work.get(work));
        let number = |number: Option<i32>| number.map(|number| (named.kind, number));
        let own = || self.by_number.get(&number(named.tmdb_id)?);
        let other = || self.by_tvdb.get(&number(named.tvdb_id)?);
        work.or_else(own).or_else(other).copied()
    }

    /// The entry of what a row names.
    #[must_use]
    pub fn find(&self, named: &TitleRef, name: &str) -> Option<i32> {
        if let Some(entry) = self.numbered(named) {
            return Some(entry);
        }
        let key = (named.kind, title_key(name));
        let has_number = named.has_id() || named.tvdb_id.is_some();
        if has_number && self.unnumbered.contains(&key) {
            return None;
        }
        // Two numbers at one catalogue are two titles.
        let may_be = |one: &&Alike| {
            let is_other = named.has_id() && one.has_id || named.tvdb_id.is_some() && one.has_tvdb;
            !is_other && !self.claimed.contains(&one.entry)
        };
        let alike = self.by_name.get(&key)?.iter().filter(may_be);
        alike.min().map(|one| one.entry)
    }

    /// The entry of a title.
    #[must_use]
    pub fn of_title(&self, title: i32) -> Option<i32> {
        self.by_title.get(&title).copied()
    }
}

#[cfg(test)]
mod tests {
    use renar_model_titles::Kind;
    use renar_platform_database::Identity;

    use super::{Index, Names, TitleRef};

    fn named(by: &Identity<'_>) -> TitleRef {
        let number = |is_it, number: &i32| Some(*number).filter(|_| is_it);
        let (own, other) = match by {
            Identity::Tmdb(id) => (number(true, id), None),
            Identity::Tvdb(id) => (None, number(true, id)),
            Identity::Work(_) | Identity::Name(_) => (None, None),
        };
        TitleRef {
            kind: Kind::Series,
            tmdb_id: own,
            tvdb_id: other,
            work_id: None,
        }
    }

    /// Entries 1, 2 and so on, all called Dark.
    fn index(entries: &[(Option<i32>, Option<i32>)]) -> Index {
        let mut index = Index::default();
        for (entry, (own, other)) in (1..).zip(entries) {
            let names = Names {
                kind: Kind::Series,
                tmdb_id: *own,
                tvdb_id: *other,
                work_id: None,
                key: "dark".to_owned(),
            };
            index.insert((entry, entry), names);
        }
        index
    }

    /// What each of these rows finds, one after the other.
    fn found(mut index: Index, rows: &[Identity<'_>]) -> Vec<Option<i32>> {
        for row in rows {
            index.expect(&named(row), "Dark");
        }
        let find = |row| {
            let entry = index.find(&named(row), "Dark");
            entry.inspect(|entry| index.claim(*entry))
        };
        rows.iter().map(find).collect()
    }

    const BY_NAME: Identity<'_> = Identity::Name("Dark");

    #[test]
    fn a_row_without_a_number_prefers_the_entry_without_one() {
        let every = [(Some(5), None), (None, Some(200)), (None, None)];
        for (count, expected) in [(3, 3), (2, 2), (1, 1)] {
            assert_eq!(found(index(&every[..count]), &[BY_NAME]), [Some(expected)]);
        }
    }

    #[test]
    fn a_name_leads_to_no_entry_of_another_row() {
        let rows = [BY_NAME, Identity::Tmdb(5)];
        assert_eq!(found(index(&[(Some(5), None)]), &rows), [None, Some(1)]);
        let rows = [Identity::Tmdb(6), BY_NAME, BY_NAME];
        let only = index(&[(None, None)]);
        assert_eq!(found(only, &rows), [None, Some(1), None]);
    }

    #[test]
    fn a_series_is_found_by_its_other_number_and_not_taken_for_another() {
        let entries = [(Some(5), Some(200)), (Some(6), None)];
        let rows = [200, 201, 202].map(Identity::Tvdb);
        let expected = [Some(1), Some(2), None];
        assert_eq!(found(index(&entries), &rows), expected);
        assert_eq!(found(index(&[(None, None)]), &rows[..1]), [Some(1)]);
    }
}

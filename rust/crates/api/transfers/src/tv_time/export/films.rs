/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.692064
+ Revised: 	2026/12/28 13:19:17.083513
*/

//! The films of an export. Each has a row for everything its owner did with it.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use renar_model_auth::strip;
use renar_model_titles::title_key;

use super::super::answers::year_of;
use super::super::tables::{Cells, Table, Tables};
use super::moment;
use crate::refusal::Refusal;
use crate::values::{seconds_cell, title_cell};

const FILMS: Table = Table {
    name: "tracking-prod-records.csv",
    columns: &[
        "movie_name",
        "type",
        "created_at",
        "runtime",
        "release_date",
        "uuid",
    ],
    is_keyed: false,
};

/// A film.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Film {
    pub is_watched: bool,
    /// When it was, the first time.
    pub at: Option<DateTime<Utc>>,
    /// In minutes.
    pub runtime: Option<i32>,
    /// The year it came out, as the export writes it.
    pub year: Option<String>,
    /// Whether the export has another film of its name.
    pub has_namesakes: bool,
}

impl Film {
    /// Takes what other rows say of the same film.
    fn join(&mut self, other: &Self) {
        self.is_watched |= other.is_watched;
        self.at = [self.at, other.at].into_iter().flatten().min();
        self.runtime = self.runtime.or(other.runtime);
        self.year = self.year.take().or_else(|| other.year.clone());
    }
}

/// What tells the film of a row from the others: the key of its name, and its year. A row that has no year has
/// its id for one, until all are read.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Which {
    key: String,
    year: Option<String>,
    id: String,
}

/// The films of an export.
#[derive(Debug, Default)]
pub struct Films {
    /// By name, in the order they first come up.
    pub every: Vec<(String, Film)>,
    /// The one that each name stands for by itself.
    by_name: HashMap<String, usize>,
    ids: HashMap<String, (String, Option<String>)>,
}

/// The films while their rows are read.
#[derive(Debug, Default)]
struct Rows {
    /// In the order they first come up, with their names.
    films: Vec<(Which, String, Film)>,
    places: HashMap<Which, usize>,
    /// What the ids that lists have stand for: a name and a year.
    ids: HashMap<String, (String, Option<String>)>,
}

/// Seconds in minutes, a half to the even one. None for none at all.
fn minutes(seconds: i32) -> Option<i32> {
    let (whole, rest) = (seconds / 60, seconds % 60);
    let is_more = rest > 30 || (rest == 30 && whole % 2 == 1);
    Some(whole + i32::from(is_more)).filter(|minutes| *minutes > 0)
}

impl Rows {
    fn add(&mut self, cells: &Cells<'_>) {
        let name = title_cell(cells.get(0).as_deref());
        if name.is_empty() {
            return;
        }
        let year = year_of(&cells.text(4)).map(str::to_owned);
        let id = strip(&cells.text(5)).to_owned();
        if !id.is_empty() {
            let named = self.ids.entry(id.clone());
            let named = named.or_insert_with(|| (name.clone(), None));
            named.1 = named.1.take().or_else(|| year.clone());
        }
        let film = self.film_of(name, (year, id));
        if cells.is(1, "watch") || cells.is(1, "rewatch") {
            film.is_watched = true;
            film.at = film.at.or_else(|| moment(cells.get(2).as_deref()));
        }
        let runtime = seconds_cell(cells.get(3).as_deref()).and_then(minutes);
        film.runtime = runtime.or(film.runtime);
    }

    fn film_of(&mut self, name: String, (year, id): (Option<String>, String)) -> &mut Film {
        let which = Which {
            key: title_key(&name),
            id: if year.is_some() { String::new() } else { id },
            year,
        };
        let place = *self.places.entry(which.clone()).or_insert_with(|| {
            let film = Film {
                year: which.year.clone(),
                ..Film::default()
            };
            self.films.push((which, name, film));
            self.films.len() - 1
        });
        &mut self.films[place].2
    }

    /// The only film with a year of each name; none for a name that has several.
    fn only_ones(&self) -> HashMap<&str, Option<&Which>> {
        let mut only = HashMap::new();
        for (which, ..) in self.films.iter().filter(|(which, ..)| which.year.is_some()) {
            let known = only.entry(which.key.as_str());
            known.and_modify(|one| *one = None).or_insert(Some(which));
        }
        only
    }

    /// The film that a row without a year is about: the one that another row with its id is about, or the
    /// only one of its name. Else such rows are a film by themselves, since nothing says which of several.
    fn home(&self, which: &Which, only: &HashMap<&str, Option<&Which>>) -> Which {
        if which.year.is_some() {
            return which.clone();
        }
        let of_year = |year| Which {
            key: which.key.clone(),
            year,
            id: String::new(),
        };
        let told = self.ids.get(&which.id).and_then(|(_, year)| year.clone());
        let told = told.map(|year| of_year(Some(year)));
        let told = told.filter(|told| self.places.contains_key(told));
        told.or_else(|| only.get(which.key.as_str()).copied().flatten().cloned())
            .unwrap_or_else(|| of_year(None))
    }

    /// The films, each once.
    fn joined(&self) -> Vec<(String, Film)> {
        let only = self.only_ones();
        let mut every: Vec<(String, Film)> = Vec::new();
        let mut places = HashMap::new();
        for (which, name, film) in &self.films {
            let place = *places.entry(self.home(which, &only)).or_insert(every.len());
            match every.get_mut(place) {
                Some((_, known)) => known.join(film),
                None => every.push((name.clone(), film.clone())),
            }
        }
        every
    }
}

impl Films {
    /// Reads them.
    pub fn read(tables: &mut Tables<'_>) -> Result<Self, Refusal> {
        let mut rows = Rows::default();
        tables.each(&FILMS, |cells| rows.add(cells))?;
        Ok(Self::of(rows))
    }

    fn of(rows: Rows) -> Self {
        let mut every = rows.joined();
        let mut named: HashMap<String, Vec<usize>> = HashMap::new();
        for (place, (name, _)) in every.iter().enumerate() {
            named.entry(title_key(name)).or_default().push(place);
        }
        let mut by_name = HashMap::new();
        for (key, places) in named {
            for place in &places {
                every[*place].1.has_namesakes = places.len() > 1;
            }
            let watched = places.iter().find(|place| every[**place].1.is_watched);
            by_name.extend(watched.or(places.first()).map(|place| (key, *place)));
        }
        Self {
            every,
            by_name,
            ids: rows.ids,
        }
    }

    /// The film that a name stands for. Of several, that is the first that was watched, or the first.
    pub fn named(&self, name: &str) -> Option<&Film> {
        let place = self.by_name.get(&title_key(name))?;
        self.every.get(*place).map(|(_, film)| film)
    }

    /// The name and the year of what a list calls by this id.
    pub fn of_id(&self, id: &str) -> Option<&(String, Option<String>)> {
        self.ids.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::minutes;

    #[test]
    fn seconds_are_rounded_to_minutes_as_python_rounds() {
        let read = [0, 29, 30, 31, 90, 150, 151, 6000].map(minutes);
        let some = [
            None,
            None,
            None,
            Some(1),
            Some(2),
            Some(2),
            Some(3),
            Some(100),
        ];
        assert_eq!(read, some);
    }
}

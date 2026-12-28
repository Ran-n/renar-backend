/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.692064
+ Revised: 	2026/12/28 15:01:07.174111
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

/// What tells the film of a row from the others while they are read: the key of its name, and its id. A row that
/// has no id has its year for one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Which {
    Id(String, String),
    Year(String, Option<String>),
}

impl Which {
    const fn key(&self) -> &String {
        let (Self::Id(key, _) | Self::Year(key, _)) = self;
        key
    }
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
            let at = moment(cells.get(2).as_deref());
            film.at = [film.at, at].into_iter().flatten().min();
        }
        let runtime = seconds_cell(cells.get(3).as_deref()).and_then(minutes);
        film.runtime = runtime.or(film.runtime);
    }

    /// The film of a row. Its year is the first that any of its rows has.
    fn film_of(&mut self, name: String, (year, id): (Option<String>, String)) -> &mut Film {
        let key = title_key(&name);
        let which = if id.is_empty() {
            Which::Year(key, year.clone())
        } else {
            Which::Id(key, id)
        };
        let place = *self.places.entry(which.clone()).or_insert_with(|| {
            self.films.push((which, name, Film::default()));
            self.films.len() - 1
        });
        let film = &mut self.films[place].2;
        film.year = film.year.take().or(year);
        film
    }

    /// The only year that films of each name have; none for a name that has several.
    fn only_years(&self) -> HashMap<&str, Option<&str>> {
        let mut only = HashMap::new();
        for (which, _, film) in &self.films {
            let Some(year) = film.year.as_deref() else {
                continue;
            };
            let known = only.entry(which.key().as_str()).or_insert(Some(year));
            *known = known.filter(|known| *known == year);
        }
        only
    }

    /// The films, each once: by name and year. One without a year is the only one of its name. Else such are a
    /// film by themselves, since nothing says which of several.
    fn joined(&self) -> Vec<(String, Film)> {
        let only = self.only_years();
        let mut every: Vec<(String, Film)> = Vec::new();
        let mut places = HashMap::new();
        for (which, name, film) in &self.films {
            let key = which.key().as_str();
            let only = || only.get(key).copied().flatten();
            let year = film.year.as_deref().or_else(only);
            let place = *places.entry((key, year)).or_insert(every.len());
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

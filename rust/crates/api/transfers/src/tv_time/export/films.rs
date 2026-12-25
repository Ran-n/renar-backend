/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.692064
+ Revised: 	2026/12/25 19:45:13.231406
*/

//! The films of an export. Each has a row for everything its owner did with it.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use renar_model_auth::strip;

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
}

/// The films of an export.
#[derive(Debug, Default)]
pub struct Films {
    /// By name, in the order they first come up.
    pub every: Vec<(String, Film)>,
    places: HashMap<String, usize>,
    /// What the ids that lists have stand for: a name and a year.
    ids: HashMap<String, (String, Option<String>)>,
}

/// Seconds in minutes, a half to the even one. None for none at all.
fn minutes(seconds: i32) -> Option<i32> {
    let (whole, rest) = (seconds / 60, seconds % 60);
    let is_more = rest > 30 || (rest == 30 && whole % 2 == 1);
    Some(whole + i32::from(is_more)).filter(|minutes| *minutes > 0)
}

impl Films {
    /// Reads them.
    pub fn read(tables: &mut Tables<'_>) -> Result<Self, Refusal> {
        let mut films = Self::default();
        tables.each(&FILMS, |cells| films.add(cells))?;
        Ok(films)
    }

    /// The film of this name.
    pub fn named(&self, name: &str) -> Option<&Film> {
        let place = self.places.get(name)?;
        self.every.get(*place).map(|(_, film)| film)
    }

    /// The name and the year of what a list calls by this id.
    pub fn of_id(&self, id: &str) -> Option<&(String, Option<String>)> {
        self.ids.get(id)
    }

    fn add(&mut self, cells: &Cells<'_>) {
        let name = title_cell(cells.get(0).as_deref());
        if name.is_empty() {
            return;
        }
        let year = year_of(&cells.text(4)).map(str::to_owned);
        let id = strip(&cells.text(5)).to_owned();
        if !id.is_empty() {
            let named = (name.clone(), year.clone());
            self.ids.entry(id).or_insert(named);
        }
        let place = *self.places.entry(name.clone()).or_insert_with(|| {
            self.every.push((name, Film::default()));
            self.every.len() - 1
        });
        let film = &mut self.every[place].1;
        if cells.is(1, "watch") || cells.is(1, "rewatch") {
            film.is_watched = true;
            film.at = film.at.or_else(|| moment(cells.get(2).as_deref()));
        }
        let runtime = seconds_cell(cells.get(3).as_deref()).and_then(minutes);
        film.runtime = runtime.or(film.runtime);
        film.year = year.or_else(|| film.year.take());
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

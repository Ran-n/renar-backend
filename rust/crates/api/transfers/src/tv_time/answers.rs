/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.436471
+ Revised: 	2026/12/28 15:01:07.037419
*/

//! What the film catalogue answers, as far as an import uses it.

use std::ops::RangeInclusive;

use renar_model_titles::fields::{count, items, object, objects};
use renar_model_titles::{Kind, POSTER_BASE};
use serde_json::{Map, Value};

use super::names::alike;
use crate::values::title_name;

/// A film or series that a catalogue's search gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub kind: Kind,
    pub tmdb_id: i32,
    /// Its name there, empty if it has none.
    pub name: String,
    original_name: String,
    pub poster_url: Option<String>,
    /// The year it came out.
    pub year: Option<i32>,
}

/// What the film catalogue says of a series beside that.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub poster_url: Option<String>,
    pub runtime: Option<i32>,
    pub total_episodes: Option<i32>,
    pub genres: Vec<String>,
}

/// The years something can have come out. TV Time writes a date that it doesn't have as one of the year 1.
const YEARS: RangeInclusive<i32> = 1870..=2100;

/// The year at the start of a date, if a film or series can be of it.
pub fn year_of(date: &str) -> Option<&str> {
    let year = date.get(..4)?;
    let is_number = year.bytes().all(|byte| byte.is_ascii_digit());
    let is_year = is_number && year.parse().is_ok_and(|year| YEARS.contains(&year));
    is_year.then_some(year)
}

fn poster(details: &Map<String, Value>) -> Option<String> {
    let path = details.get("poster_path")?.as_str()?;
    (!path.is_empty()).then(|| format!("{POSTER_BASE}{path}"))
}

impl Match {
    /// Reads one of a search's results. None without a number that can be stored.
    pub fn of(kind: Kind, result: &Map<String, Value>) -> Option<Self> {
        let (name, original_name, date) = if kind == Kind::Film {
            ("title", "original_title", "release_date")
        } else {
            ("name", "original_name", "first_air_date")
        };
        let text = |field: &str| {
            result
                .get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        Some(Self {
            kind,
            tmdb_id: count(result.get("id"))?,
            name: title_name(result.get(name)),
            original_name: text(original_name).to_owned(),
            poster_url: poster(result),
            year: year_of(text(date)).and_then(|year| year.parse().ok()),
        })
    }

    /// How alike its name and another are, from 0 to 1.
    pub fn likeness(&self, name: &str) -> f64 {
        alike(name, &self.name).max(alike(name, &self.original_name))
    }
}

/// The mean of the runtimes a series is said to have.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a sum of a few runtimes"
)]
fn runtime(details: &Map<String, Value>) -> Option<i32> {
    let given = items(details.get("episode_run_time"));
    let times: Vec<f64> = given.iter().filter_map(Value::as_f64).collect();
    if times.is_empty() {
        return count(object(details.get("last_episode_to_air")).get("runtime"));
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    Some(mean.round_ties_even() as i32)
}

/// Reads a series' own page.
pub fn details(answer: &Map<String, Value>) -> Details {
    let genres = objects(answer.get("genres")).filter_map(|genre| genre.get("name")?.as_str());
    Details {
        poster_url: poster(answer),
        runtime: runtime(answer),
        total_episodes: count(answer.get("number_of_episodes")),
        genres: genres.map(str::to_owned).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::year_of;

    #[test]
    fn only_a_year_something_can_be_of_is_one() {
        let read = |date| year_of(date);
        assert_eq!(read("1995-12-15"), Some("1995"));
        assert_eq!(read("1874-12-09"), Some("1874"));
        for none in [
            "",
            "0001-01-01",
            "0000-00-00",
            "9999-12-31",
            "20x5",
            "+199",
            "ñandú",
        ] {
            assert_eq!(read(none), None, "{none}");
        }
    }
}

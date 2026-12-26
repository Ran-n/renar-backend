/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:02.406891
+ Revised: 	2026/12/26 01:26:08.037786
*/

//! The facts of a film or a series that are kept from the catalogue's answer about it.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use serde_json::{Map, Value};

use crate::Kind;
use crate::fields::{
    MOST_SEASONS, count, cut, day, fitting, items, minutes, number, object, objects, text, text_cut,
};
use crate::pictures::{BACKDROP_BASE, POSTER_BASE};

const LONGEST_ID: usize = 20;
const LONGEST_ADDRESS: usize = 500;
const LONGEST_TITLE: usize = 300;
const LONGEST_NAME: usize = 200;

/// The next episode of a series. Each part may be unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NextEpisode {
    /// The day it is shown.
    pub air_date: Option<NaiveDate>,
    /// Its season.
    pub season: Option<i32>,
    /// Its number there.
    pub number: Option<i32>,
    /// Its name.
    pub name: Option<String>,
}

/// What only a series has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShowFacts {
    /// How many episodes are announced.
    pub total_episodes: Option<i32>,
    /// How many seasons.
    pub total_seasons: Option<i32>,
    /// Whether it goes on: `Returning Series`, `Ended`…
    pub status: Option<String>,
    /// The next episode.
    pub next: NextEpisode,
}

/// See the module. Of most of them a missing one leaves what is stored; the text about the title,
/// the status, the release date and the next episode are replaced also by nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Its name.
    pub title: Option<String>,
    /// What it is about.
    pub overview: Option<String>,
    /// Its motto.
    pub tagline: Option<String>,
    /// The title in its own language.
    pub original_title: Option<String>,
    /// Its id at the Internet Movie Database.
    pub imdb_id: Option<String>,
    /// Its item at Wikidata.
    pub wikidata_id: Option<String>,
    /// Its number at `TheTVDB`.
    pub tvdb_id: Option<i32>,
    /// The address of its poster.
    pub poster_url: Option<String>,
    /// The address of its backdrop.
    pub backdrop_url: Option<String>,
    /// How many people voted on it there.
    pub votes: Option<i32>,
    /// Its genres.
    pub genres: Vec<String>,
    /// The year it came out.
    pub year: Option<i32>,
    /// How long it runs, or an episode of it.
    pub runtime: Option<i32>,
    /// The day a film came out.
    pub release_date: Option<NaiveDate>,
    /// What only a series has; none for a film.
    pub show: Option<ShowFacts>,
    /// The language it was made in.
    pub language: Option<String>,
    /// The countries it was made in, in two letters.
    pub countries: Vec<String>,
    /// Who made it: the catalogue's number and the name.
    pub companies: Vec<(i32, String)>,
    /// Who showed it.
    pub networks: Vec<(i32, String)>,
}

fn named(list: Option<&Value>) -> Vec<(i32, String)> {
    let mut seen = HashSet::new();
    let read = |one: &Map<String, Value>| {
        let id = number(one.get("id"))?;
        let name = one.get("name").filter(|name| name.is_string());
        let shown = text_cut(name, LONGEST_NAME).unwrap_or_else(|| "?".to_owned());
        name.map(|_| (id, shown))
    };
    objects(list)
        .filter_map(read)
        .filter(|(id, _)| seen.insert(*id))
        .collect()
}

/// A film lists its countries as objects, a series as codes.
fn countries(kind: Kind, details: &Map<String, Value>) -> Vec<String> {
    let codes: Vec<&Value> = if kind == Kind::Film {
        objects(details.get("production_countries"))
            .filter_map(|country| country.get("iso_3166_1"))
            .collect()
    } else {
        items(details.get("origin_country")).iter().collect()
    };
    let mut valid = Vec::new();
    for code in codes.into_iter().filter_map(Value::as_str) {
        let code = code.to_uppercase();
        let is_code = code.chars().count() == 2 && code.chars().all(char::is_alphabetic);
        if is_code && !valid.contains(&code) {
            valid.push(code);
        }
    }
    valid
}

fn picture(base: &str, path: Option<&Value>) -> Option<String> {
    fitting(format!("{base}{}", text(path)?), LONGEST_ADDRESS)
}

/// A number of a catalogue rounded the way Python rounds the mean of whole numbers.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a mean of runtimes is as small as they are"
)]
fn mean(minutes: &[i32]) -> i32 {
    let sum: i64 = minutes.iter().copied().map(i64::from).sum();
    (sum as f64 / minutes.len() as f64).round_ties_even() as i32
}

/// The mean of the runtimes it names, else that of the last episode.
fn episode_runtime(details: &Map<String, Value>) -> Option<i32> {
    let named: Vec<i32> = items(details.get("episode_run_time"))
        .iter()
        .filter_map(|one| minutes(Some(one)))
        .collect();
    if named.is_empty() {
        minutes(object(details.get("last_episode_to_air")).get("runtime"))
    } else {
        Some(mean(&named))
    }
}

fn above_zero(count: Option<i32>) -> Option<i32> {
    count.filter(|count| *count > 0)
}

fn show(details: &Map<String, Value>) -> ShowFacts {
    let next = object(details.get("next_episode_to_air"));
    let seasons = count(details.get("number_of_seasons"));
    ShowFacts {
        total_episodes: above_zero(count(details.get("number_of_episodes"))),
        total_seasons: above_zero(seasons).filter(|seasons| *seasons <= MOST_SEASONS),
        status: text_cut(details.get("status"), 30),
        next: NextEpisode {
            air_date: day(next.get("air_date")),
            season: count(next.get("season_number")),
            number: count(next.get("episode_number")),
            name: text_cut(next.get("name"), LONGEST_TITLE),
        },
    }
}

impl Facts {
    /// The facts of a film's or a series' details.
    #[must_use]
    pub fn read(kind: Kind, details: &Map<String, Value>) -> Self {
        let ids = object(details.get("external_ids"));
        let title = |name: &str| text_cut(details.get(name), LONGEST_TITLE);
        let imdb_id = text(ids.get("imdb_id")).or_else(|| text(details.get("imdb_id")));
        let fits = |id: Option<&str>| fitting(id?.to_owned(), LONGEST_ID);
        let is_film = kind == Kind::Film;
        let out = day(details.get(if is_film {
            "release_date"
        } else {
            "first_air_date"
        }));
        let genres = objects(details.get("genres")).filter_map(|genre| text(genre.get("name")));
        Self {
            title: title(if is_film { "title" } else { "name" }),
            overview: text_cut(details.get("overview"), 2000),
            tagline: text_cut(details.get("tagline"), 500),
            original_title: title("original_title").or_else(|| title("original_name")),
            imdb_id: fits(imdb_id),
            wikidata_id: fits(text(ids.get("wikidata_id"))),
            tvdb_id: number(ids.get("tvdb_id")),
            poster_url: picture(POSTER_BASE, details.get("poster_path")),
            backdrop_url: picture(BACKDROP_BASE, details.get("backdrop_path")),
            votes: count(details.get("vote_count")),
            genres: genres.map(str::to_owned).collect(),
            year: out.map(|day| day.year()),
            runtime: if is_film {
                minutes(details.get("runtime"))
            } else {
                episode_runtime(details)
            },
            release_date: out.filter(|_| is_film),
            show: (!is_film).then(|| show(details)),
            language: text(details.get("original_language")).map(|language| cut(language, 10)),
            countries: countries(kind, details),
            companies: named(details.get("production_companies")),
            networks: named(details.get("networks")),
        }
    }
}

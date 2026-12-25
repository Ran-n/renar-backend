/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.190122
+ Revised: 	2026/12/25 16:38:40.679904
*/

//! Reading `TheTVDB`'s records, where what isn't of the right kind counts as missing.

use chrono::NaiveDate;
use renar_model_titles::LONGEST_POSTER;
use renar_model_titles::fields::{count, day, items, minutes, object, objects, text_cut};
use serde_json::{Map, Value};

type Record = Map<String, Value>;

/// Each name costs a search at the film catalogue. Most series have a handful.
const MOST_NAMES: usize = 12;
const LATEST_YEAR: i32 = 2100;
const ANY_LENGTH: usize = usize::MAX;

/// A series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// The names it goes by, its own first.
    pub names: Vec<String>,
    /// Its name.
    pub name: Option<String>,
    /// The address of its poster.
    pub poster_url: Option<String>,
    /// What it is about.
    pub overview: Option<String>,
    /// Whether it goes on.
    pub status: Option<String>,
    /// How long an episode runs, in minutes.
    pub runtime: Option<i32>,
    /// The year it began.
    pub year: Option<i32>,
}

/// An episode of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesEpisode {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// Its name.
    pub name: Option<String>,
    /// The day it was shown.
    pub air_date: Option<NaiveDate>,
    /// How long it runs, in minutes.
    pub runtime: Option<i32>,
}

/// A number of a series there, from a file: it goes into an address as it is.
#[must_use]
pub fn series_id(text: &str) -> Option<i32> {
    let is_number = text.len() <= 10 && text.bytes().all(|byte| byte.is_ascii_digit());
    let id = text.parse().ok().filter(|_| is_number);
    id.filter(|id| *id > 0)
}

/// Notes an answer without a record.
pub fn nothing(path: &str) -> Option<Record> {
    tracing::warn!("TheTVDB answered {path} with no record");
    None
}

fn names(record: &Record) -> Vec<String> {
    let aliases = items(record.get("aliases")).iter();
    let aliases = aliases.filter_map(|alias| alias.get("name").unwrap_or(alias).as_str());
    let own = record.get("name").and_then(Value::as_str);
    let mut names: Vec<String> = Vec::new();
    for name in own.into_iter().chain(aliases) {
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names.truncate(MOST_NAMES);
    names
}

/// A poster is kept only from its own host, and only when its address fits.
fn poster(record: &Record) -> Option<String> {
    let address = record.get("image")?.as_str()?;
    let is_kept = address.starts_with(super::ARTWORK) && address.chars().count() <= LONGEST_POSTER;
    is_kept.then(|| address.to_owned())
}

/// A year is a text there, or a number.
fn year(value: Option<&Value>) -> Option<i32> {
    let year = match value? {
        Value::String(text)
            if text.len() <= 4 && text.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            text.parse().ok()?
        }
        number => i32::try_from(number.as_i64()?).ok()?,
    };
    (1..=LATEST_YEAR).contains(&year).then_some(year)
}

/// Reads a series.
pub fn series(record: &Record) -> Series {
    Series {
        names: names(record),
        name: text_cut(record.get("name"), ANY_LENGTH),
        poster_url: poster(record),
        overview: text_cut(record.get("overview"), 2000),
        status: text_cut(object(record.get("status")).get("name"), 30),
        runtime: minutes(record.get("averageRuntime")),
        year: year(record.get("year")),
    }
}

/// Reads its episodes; one without its numbers is passed over.
pub fn episodes(record: &Record) -> Vec<SeriesEpisode> {
    let read = |one: &Record| {
        Some(SeriesEpisode {
            season: count(one.get("seasonNumber"))?,
            number: count(one.get("number"))?,
            name: text_cut(one.get("name"), 300),
            air_date: day(one.get("aired")),
            runtime: minutes(one.get("runtime")),
        })
    };
    objects(record.get("episodes")).filter_map(read).collect()
}

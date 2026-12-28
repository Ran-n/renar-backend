/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.756192
+ Revised: 	2026/12/28 13:19:17.167597
*/

//! The films of an export.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use futures_util::{StreamExt, stream};
use renar_model_library::Status;
use renar_model_titles::{Kind, title_key};
use renar_platform_database::TitleSpec;
use renar_platform_database::library::{Moment, WatchPlace};

use super::answers::Match;
use super::catalogue::Catalogue;
use super::entries::{Outcome, Row, Takes};
use super::export::{Film, Films};
use super::known::ByName;
use super::{AT_ONCE, Import, dated};
use crate::refusal::Refusal;

/// The entry that the name of a film stands for.
#[derive(Debug, Clone, Copy)]
struct Named {
    entry: i32,
    is_watched: bool,
    has_namesakes: bool,
}

/// The entries of the films of an export, by what its other tables call them.
#[derive(Debug, Default)]
pub struct FilmEntries {
    /// By the key of the name and the year.
    by_year: HashMap<(String, Option<String>), i32>,
    by_name: HashMap<String, Named>,
}

impl FilmEntries {
    fn add(&mut self, (name, film): (&str, &Film), entry: i32) {
        let key = title_key(name);
        let year = film.year.clone();
        self.by_year.insert((key.clone(), year), entry);
        let one = Named {
            entry,
            is_watched: film.is_watched,
            has_namesakes: film.has_namesakes,
        };
        match self.by_name.entry(key) {
            Entry::Vacant(place) => {
                place.insert(one);
            }
            Entry::Occupied(mut known) if one.is_watched && !known.get().is_watched => {
                known.insert(one);
            }
            Entry::Occupied(_) => {}
        }
    }

    /// The one that the key of a name stands for by itself. Of several, that is one that was watched, if any.
    pub fn named(&self, key: &str) -> Option<i32> {
        self.by_name.get(key).map(|named| named.entry)
    }

    /// The one of a name and a year. Without a year, the only one of the name.
    pub fn of(&self, film: &(String, Option<String>)) -> Option<i32> {
        let only = || {
            let named = self.by_name.get(&film.0);
            let named = named.filter(|named| film.1.is_none() && !named.has_namesakes);
            named.map(|named| named.entry)
        };
        self.by_year.get(film).copied().or_else(only)
    }
}

/// The year a film came out, as a number.
fn year_of(film: &Film) -> Option<i32> {
    film.year.as_ref().and_then(|year| year.parse().ok())
}

/// What leads from a film's name to an entry that is there.
fn by_name(film: &Film) -> ByName {
    if film.has_namesakes {
        ByName::WithYear(year_of(film))
    } else {
        ByName::Alone
    }
}

/// When a film was watched.
fn moment(film: &Film) -> Moment {
    let (at, origin) = dated(film.at);
    Moment {
        at,
        utc_offset: None,
        origin,
        place: WatchPlace::default(),
    }
}

fn row(name: &str, film: &Film, found: Option<Match>) -> Row {
    let year = year_of(film);
    let bare = TitleSpec {
        kind: Kind::Film,
        title: name.to_owned(),
        year,
        runtime_minutes: film.runtime,
        ..TitleSpec::default()
    };
    let spec = match found {
        Some(found) => TitleSpec {
            kind: found.kind,
            tmdb_id: Some(found.tmdb_id),
            title: if found.name.is_empty() {
                bare.title
            } else {
                found.name
            },
            year: found.year.or(year),
            poster_url: found.poster_url,
            ..bare
        },
        None => bare,
    };
    Row {
        spec,
        tvdb_id: None,
        key: title_key(name),
        by_name: by_name(film),
        status: if film.is_watched {
            Status::Completed
        } else {
            Status::WantToWatch
        },
        is_favorite: false,
        rating: None,
        episodes: None,
        takes: Takes::Watched,
        watched: film.is_watched.then(|| moment(film)),
    }
}

async fn look_up<'a>(
    catalogue: Catalogue<'_>,
    (name, film): (&'a str, &'a Film),
) -> (&'a str, &'a Film, Option<Match>) {
    let found = catalogue.film_named(name, film.year.as_deref()).await;
    (name, film, found)
}

impl Import<'_> {
    /// Whether a film needs no look: it is known by this very name, and only a film that was
    /// watched changes what is there.
    fn is_settled(&mut self, name: &str, film: &Film) -> bool {
        let key = title_key(name);
        let known = self.known.without_number((Kind::Film, &key), by_name(film));
        let Some(entry) = known.filter(|_| !film.is_watched) else {
            return false;
        };
        self.films.add((name, film), entry);
        self.summary.skipped += 1;
        true
    }

    fn count_film(&mut self, outcome: Outcome) {
        if outcome.is_new {
            self.summary.movies += 1;
        } else if outcome.is_twice {
            // Its first row was counted.
        } else if outcome.is_changed {
            self.summary.updated += 1;
        } else {
            self.summary.skipped += 1;
        }
    }

    async fn put_film(
        &mut self,
        (name, film, found): (&str, &Film, Option<Match>),
    ) -> Result<(), Refusal> {
        if found.is_none() {
            self.summary.unmatched.push(name.to_owned());
        }
        let outcome = match self.put(&row(name, film, found)).await {
            Ok(Some(outcome)) => outcome,
            Ok(None) => {
                tracing::warn!("the entry of a film went away during its import");
                self.summary.errors += 1;
                return Ok(());
            }
            Err(refusal) => return self.fail("storing a film", refusal),
        };
        self.films.add((name, film), outcome.entry);
        self.count_film(outcome);
        Ok(())
    }
}

/// Imports the films.
pub async fn import(import: &mut Import<'_>, films: &Films) -> Result<(), Refusal> {
    let total = films.every.len();
    import.reporter.stage("Matching movies", total);
    let every = films.every.iter().map(|(name, film)| (name.as_str(), film));
    let left: Vec<_> = every
        .filter(|(name, film)| !import.is_settled(name, film))
        .collect();
    let mut done = total - left.len();
    let catalogue = import.catalogue();
    let lookups: Vec<_> = left
        .into_iter()
        .map(|film| look_up(catalogue, film))
        .collect();
    let mut found = stream::iter(lookups).buffered(AT_ONCE);
    while let Some(film) = found.next().await {
        done += 1;
        import.reporter.done(done);
        import.put_film(film).await?;
    }
    Ok(())
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.756192
+ Revised: 	2026/12/27 23:59:19.543833
*/

//! The films of an export.

use futures_util::{StreamExt, stream};
use renar_model_library::Status;
use renar_model_titles::{Kind, title_key};
use renar_platform_database::TitleSpec;
use renar_platform_database::library::{Moment, Scope, WatchPlace};

use super::answers::Match;
use super::catalogue::Catalogue;
use super::entries::{Outcome, Row, Takes};
use super::export::{Film, Films};
use super::{AT_ONCE, Import, dated};
use crate::refusal::Refusal;

fn row(name: &str, film: &Film, found: Option<Match>) -> Row {
    let year = film.year.as_ref().and_then(|year| year.parse().ok());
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
        status: if film.is_watched {
            Status::Completed
        } else {
            Status::WantToWatch
        },
        is_favorite: false,
        rating: None,
        episodes: None,
        takes: Takes::Watched,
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
        let known = self.known.without_number(Kind::Film, &key);
        let Some(entry) = known.filter(|_| !film.is_watched) else {
            return false;
        };
        self.films.insert(key, entry);
        self.summary.skipped += 1;
        true
    }

    /// Gives a film that was watched its first watch, unless it has one. A planned film that was
    /// only graded has none: what holds its grade becomes the watch, with the export's date.
    async fn date_film(&self, outcome: Outcome, film: &Film) -> Result<(), Refusal> {
        let entry = outcome.entry;
        let mut work = self.begin().await?;
        if work.lock_entry(entry).await?.is_none() {
            return Ok(());
        }
        let (at, origin) = dated(film.at);
        let moment = Moment {
            at,
            utc_offset: None,
            origin,
            place: WatchPlace::default(),
        };
        if work.latest_event((entry, Scope::Whole)).await?.is_none() {
            work.add_first_watch(entry, &moment).await?;
        } else if outcome.is_changed {
            work.watch_what_was_graded(entry, &moment).await?;
        } else {
            return Ok(());
        }
        work.refresh_last_watched(entry).await?;
        Ok(work.commit().await?)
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
        self.films.insert(title_key(name), outcome.entry);
        self.count_film(outcome);
        if film.is_watched
            && let Err(refusal) = self.date_film(outcome, film).await
        {
            self.fail("dating the watch of a film", refusal)?;
        }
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

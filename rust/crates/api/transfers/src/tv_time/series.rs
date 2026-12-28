/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.962116
+ Revised: 	2026/12/28 13:19:17.338628
*/

//! The series of an export.

use chrono::{NaiveDate, Utc};
use futures_util::{StreamExt, stream};
use renar_model_library::Status;
use renar_model_titles::{Kind, title_key};
use renar_platform_database::{NewEpisode, TitleSpec};

use super::catalogue::{Catalogue, Found};
use super::entries::{Outcome, Row, Takes};
use super::export::{Export, Marks, Series};
use super::known::ByName;
use super::{AT_ONCE, Import};
use crate::refusal::Refusal;
use crate::values::title_cell;

impl Marks {
    /// Where its owner was with a series, as far as TV Time says.
    fn status(&self, series: i32) -> Status {
        if self.for_later.contains(&series) {
            Status::WantToWatch
        } else if self.archived.get(&series) == Some(&true) {
            Status::Dropped
        } else {
            Status::Watching
        }
    }
}

/// How many episodes there are to have seen by a day: neither the specials nor what is still to come.
fn shown_by(episodes: &[NewEpisode], today: NaiveDate) -> i32 {
    let is_shown =
        |one: &&NewEpisode| one.season > 0 && one.air_date.is_some_and(|day| day <= today);
    i32::try_from(episodes.iter().filter(is_shown).count()).unwrap_or(i32::MAX)
}

/// How a series is named and what is known of it.
fn spec(series: &Series, found: &Found) -> TitleSpec {
    let bare = TitleSpec {
        kind: Kind::Series,
        tvdb_id: Some(series.id),
        title: series.name.clone(),
        ..TitleSpec::default()
    };
    let is_some = |number: &i32| *number != 0;
    match found {
        Found::Films(one, details) | Found::Named(one, details) => TitleSpec {
            // Everybody would see the file's number on this title.
            tvdb_id: bare.tvdb_id.filter(|_| !matches!(found, Found::Named(..))),
            tmdb_id: Some(one.tmdb_id),
            title: Some(one.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or(bare.title),
            poster_url: details.poster_url.clone(),
            runtime_minutes: details.runtime.filter(is_some),
            total_episodes: details.total_episodes.filter(is_some),
            genres: details.genres.clone(),
            ..bare
        },
        Found::Tvdb(fallback) => TitleSpec {
            title: title_cell(Some(&fallback.name)),
            poster_url: fallback.series.poster_url.clone(),
            runtime_minutes: fallback.series.runtime,
            total_episodes: Some(shown_by(&fallback.episodes, Utc::now().date_naive()))
                .filter(is_some),
            year: fallback.series.year,
            ..bare
        },
        Found::Nothing => bare,
    }
}

fn row(series: &Series, (found, marks): (Found, &Marks)) -> Row {
    Row {
        spec: spec(series, &found),
        tvdb_id: Some(series.id),
        key: title_key(&series.name),
        by_name: ByName::Alone,
        status: marks.status(series.id),
        is_favorite: series.is_favorite,
        rating: marks.grades.get(&series.id).copied().flatten(),
        episodes: match found {
            Found::Tvdb(fallback) => Some(fallback.episodes),
            Found::Films(..) | Found::Named(..) | Found::Nothing => None,
        },
        takes: Takes::Marks,
        watched: None,
    }
}

/// Looks a series up. Nothing for a row that names none.
async fn look_up<'a>(
    catalogue: Catalogue<'_>,
    series: Option<&'a Series>,
) -> Option<(&'a Series, Found)> {
    let series = series?;
    let found = catalogue.series((series.id, &series.name)).await;
    Some((series, found))
}

/// Imports the series. Gives what became of each; the caller counts them, once it is known which
/// of them got episodes.
pub async fn import(import: &mut Import<'_>, export: &Export) -> Result<Vec<Outcome>, Refusal> {
    let rows = &export.series;
    import.reporter.stage("Matching shows", rows.len());
    let catalogue = import.catalogue();
    let lookups: Vec<_> = rows
        .iter()
        .map(|row| look_up(catalogue, row.as_ref()))
        .collect();
    let mut found = stream::iter(lookups).buffered(AT_ONCE);
    let (mut outcomes, mut done) = (Vec::new(), 0);
    while let Some(one) = found.next().await {
        done += 1;
        import.reporter.done(done);
        let Some((series, found)) = one else {
            import.summary.skipped += 1;
            continue;
        };
        if found == Found::Nothing {
            import.summary.unmatched.push(series.name.clone());
            import.unmatched.insert(series.name.clone(), series.id);
        }
        match import.put(&row(series, (found, &export.marks))).await {
            Ok(Some(outcome)) => {
                import.series.insert(series.id, outcome.entry);
                outcomes.push(outcome);
            }
            Ok(None) => {
                tracing::warn!("the entry of a series went away during its import");
                import.summary.errors += 1;
            }
            Err(refusal) => import.fail("storing a series", refusal)?,
        }
    }
    Ok(outcomes)
}

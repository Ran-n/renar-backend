/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.487628
+ Revised: 	2026/12/28 04:21:23.482853
*/

//! Finding what TV Time means in the catalogues. A row costs a few questions, and nothing in the
//! database is held while they are asked. A catalogue that fails finds nothing: the title is then
//! kept by its name, and the import goes on. Once the film catalogue is silent it isn't asked about every
//! row that is left.

use std::sync::Arc;

use renar_api_shared::{App, aside};
use renar_model_titles::Kind;
use renar_model_titles::fields::{count, objects};
use renar_outside_tmdb::{Payload, TmdbError};
use renar_outside_tvdb::{Series, SeriesEpisode};
use renar_platform_database::NewEpisode;

use super::answers::{Details, Match, details};
use super::names::{split_year, without_spaces};
use crate::silence::Silence;
use crate::values::title_name;

/// How alike two names must be for one to be taken for the other. A wrong title in someone's
/// library is worse than one that isn't found.
const ALIKE: f64 = 0.8;
/// How many words are taken off a name to find something like it.
const MOST_TRIMS: usize = 2;
/// The fewest letters worth a search.
const SHORTEST: usize = 3;

/// A series that only `TheTVDB` knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    pub name: String,
    pub series: Series,
    pub episodes: Vec<NewEpisode>,
}

/// What a series of an export turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// The film catalogue has it under its number, or under a name `TheTVDB` has for that.
    Films(Match, Details),
    /// The film catalogue has something by the name in the file. That says nothing about whose
    /// number the file gives.
    Named(Match, Details),
    Tvdb(Fallback),
    Nothing,
}

/// Asks the catalogues for an import.
#[derive(Clone, Copy)]
pub struct Catalogue<'a> {
    pub app: &'a App,
    /// Of the film catalogue.
    pub silence: &'a Silence,
}

/// The one most like a name, if it is like it.
fn nearest(name: &str, found: Vec<Match>) -> Option<Match> {
    let mut best = (None, 0.0);
    for one in found {
        let likeness = one.likeness(name);
        if likeness > best.1 {
            best = (Some(one), likeness);
        }
    }
    best.0.filter(|_| best.1 >= ALIKE)
}

fn new_episode(episode: SeriesEpisode) -> NewEpisode {
    NewEpisode {
        season: episode.season,
        number: episode.number,
        name: episode.name,
        air_date: episode.air_date,
        runtime: episode.runtime,
    }
}

impl Catalogue<'_> {
    async fn ask(&self, path: &str, query: &[(&str, &str)]) -> Result<Payload, TmdbError> {
        if self.silence.is_lasting() {
            return Err(TmdbError::Unavailable);
        }
        let told = self.app.catalogues.tmdb.get(path, query).await;
        self.silence.note(&told);
        told
    }

    /// Searches by name, among those of a year if one is given.
    async fn search(
        &self,
        (kind, name): (Kind, &str),
        year: Option<&str>,
    ) -> Result<Vec<Match>, TmdbError> {
        let (path, of_year) = if kind == Kind::Film {
            ("/search/movie", "primary_release_year")
        } else {
            ("/search/tv", "first_air_date_year")
        };
        let mut query = vec![("query", name), ("include_adult", "false")];
        query.extend(year.map(|year| (of_year, year)));
        let answer = self.ask(path, &query).await?;
        let results = objects(answer.get("results"));
        Ok(results.filter_map(|one| Match::of(kind, one)).collect())
    }

    /// The first thing found by any of these searches, tried one after the other.
    async fn first_of(
        &self,
        kind: Kind,
        searches: &[(&str, Option<&str>)],
    ) -> Result<Option<Match>, TmdbError> {
        for (name, year) in searches {
            let found = self.search((kind, name), *year).await?;
            if let Some(first) = found.into_iter().next() {
                return Ok(Some(first));
            }
        }
        Ok(None)
    }

    /// Something whose name is nearly this one. The catalogue doesn't forgive a wrong letter, so
    /// it is asked for less of the name.
    async fn like(&self, (kind, name): (Kind, &str)) -> Option<Match> {
        let mut found: Vec<Match> = Vec::new();
        let mut query = name;
        for _ in 0..MOST_TRIMS {
            let Some((shorter, word)) = query.rsplit_once(' ') else {
                break;
            };
            if word.is_empty() || shorter.chars().count() < SHORTEST {
                break;
            }
            query = shorter;
            for one in self.search((kind, query), None).await.unwrap_or_default() {
                match found.iter_mut().find(|known| known.tmdb_id == one.tmdb_id) {
                    Some(known) => *known = one,
                    None => found.push(one),
                }
            }
        }
        if found.is_empty() {
            return None;
        }
        let name = name.to_owned();
        aside(move || nearest(&name, found)).await.ok().flatten()
    }

    /// A series by its name.
    pub async fn series_named(&self, name: &str) -> Option<Match> {
        let mut searches = Vec::new();
        if let Some((base, year)) = split_year(name) {
            searches.extend([(base, Some(year)), (base, None)]);
        }
        searches.push((name, None));
        let unspaced = without_spaces(name);
        searches.extend(unspaced.as_deref().map(|name| (name, None)));
        match self.first_of(Kind::Series, &searches).await {
            Ok(Some(found)) => Some(found),
            Ok(None) => self.like((Kind::Series, name)).await,
            Err(_) => None,
        }
    }

    /// A film by its name. TV Time has some series among its films, so one of those will do.
    pub async fn film_named(&self, name: &str, year: Option<&str>) -> Option<Match> {
        let mut searches = vec![(name, year)];
        searches.extend(year.map(|_| (name, None)));
        let unspaced = without_spaces(name);
        searches.extend(unspaced.as_deref().map(|name| (name, None)));
        match self.first_of(Kind::Film, &searches).await {
            Ok(Some(found)) => return Some(found),
            Ok(None) => {}
            Err(_) => return None,
        }
        match self.series_named(name).await {
            Some(found) => Some(found),
            None => self.like((Kind::Film, name)).await,
        }
    }

    /// The series with a number at `TheTVDB`, if the film catalogue has it under that.
    pub async fn numbered(&self, tvdb_id: i32) -> Option<Match> {
        let path = format!("/find/{tvdb_id}");
        let answer = self.ask(&path, &[("external_source", "tvdb_id")]).await;
        let answer = answer.ok()?;
        objects(answer.get("tv_results")).find_map(|one| Match::of(Kind::Series, one))
    }

    /// A series of an export: at the film catalogue by its number, by the names `TheTVDB` has for
    /// it, or by the export's; and if it isn't there at all, as `TheTVDB` has it.
    pub async fn series(&self, (tvdb_id, name): (i32, &str)) -> Found {
        if let Some(found) = self.numbered(tvdb_id).await {
            let details = self.details(&found).await;
            return Found::Films(found, details);
        }
        let series = self.app.catalogues.tvdb.series(tvdb_id).await;
        let names = series.iter().flat_map(|series| &series.names);
        for name in names {
            if let Some(found) = self.series_named(name).await {
                let details = self.details(&found).await;
                return Found::Films(found, details);
            }
        }
        if let Some(found) = self.series_named(name).await {
            let details = self.details(&found).await;
            return Found::Named(found, details);
        }
        let known = series.and_then(|series| Some((series.name.clone()?, series)));
        let Some((name, series)) = known else {
            return Found::Nothing;
        };
        let episodes = self.app.catalogues.tvdb.episodes(tvdb_id).await;
        Found::Tvdb(Fallback {
            name,
            series,
            episodes: episodes.into_iter().map(new_episode).collect(),
        })
    }

    async fn details(&self, found: &Match) -> Details {
        let answer = self.ask(&format!("/tv/{}", found.tmdb_id), &[]).await;
        answer.map_or_else(|_| Details::default(), |answer| details(&answer))
    }

    /// Every episode of a series, its specials too: no catalogue finds an episode by its name.
    pub async fn episodes(&self, tmdb_id: i32) -> Arc<Vec<Special>> {
        let mut episodes = Vec::new();
        let Ok(series) = self.ask(&format!("/tv/{tmdb_id}"), &[]).await else {
            return Arc::default();
        };
        for season in objects(series.get("seasons")).take(MOST_SEASONS) {
            let number = count(season.get("season_number"));
            let Some(season) = number.filter(|number| *number <= LAST_SEASON) else {
                continue;
            };
            let path = format!("/tv/{tmdb_id}/season/{season}");
            let Ok(answer) = self.ask(&path, &[]).await else {
                continue;
            };
            episodes.extend(objects(answer.get("episodes")).map(|episode| Special {
                season,
                number: count(episode.get("episode_number")),
                name: title_name(episode.get("name")),
            }));
        }
        Arc::new(episodes)
    }
}

/// How many seasons of one series are asked about.
const MOST_SEASONS: usize = 500;
const LAST_SEASON: i32 = 500;

/// An episode that a title of an export may be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Special {
    pub season: i32,
    pub number: Option<i32>,
    pub name: String,
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:28:59.333308
+ Revised: 	2026/12/25 18:28:59.333308
*/

//! Finding a film or series at the film catalogue by a name that somebody else wrote. An
//! importer does it, and the periodic task that tries again what no importer could match.
//!
//! A catalogue that fails counts as one that knows nothing: the title stays unmatched and is
//! tried again another day. What was searched for is somebody's own data, so it isn't logged.

use renar_api_shared::App;
use renar_model_titles::fields::{count, objects};
use renar_model_titles::{Kind, likeness, without_spaces, without_year};
use renar_outside_tmdb::TmdbError;
use serde_json::{Map, Value};

/// A film or series as a search of the catalogue gives it.
pub type Match = Map<String, Value>;

/// Chosen by what it must never do: hang a wrong title in someone's library.
const ALIKE_ENOUGH: f64 = 0.8;
/// How many words are left out at the end of a name to find others like it.
const MOST_TRIMMED: usize = 2;
const SHORTEST_SEARCH: usize = 3;
const NO_ADULTS: (&str, &str) = ("include_adult", "false");

type Query<'a> = Vec<(&'a str, &'a str)>;

/// The things of an answer that have a number.
async fn results(
    app: &App,
    (path, list): (&str, &str),
    query: &[(&str, &str)],
) -> Result<Vec<Match>, TmdbError> {
    let told = app.catalogues.tmdb.get(path, query).await?;
    let known = objects(told.get(list)).filter(|one| count(one.get("id")).is_some());
    Ok(known.cloned().collect())
}

/// What the first of the searches to find anything finds.
async fn first_found(
    app: &App,
    path: &str,
    searches: Vec<Query<'_>>,
) -> Result<Option<Match>, TmdbError> {
    for mut query in searches {
        query.push(NO_ADULTS);
        let found = results(app, (path, "results"), &query).await?;
        if let Some(first) = found.into_iter().next() {
            return Ok(Some(first));
        }
    }
    Ok(None)
}

/// The series with a number at `TheTVDB`, as the film catalogue knows it.
pub async fn series_of_tvdb(app: &App, number: &str) -> Option<Match> {
    let path = format!("/find/{number}");
    let query = [("external_source", "tvdb_id")];
    let found = results(app, (&path, "tv_results"), &query).await;
    let found = found.inspect_err(|error| {
        tracing::warn!("series {number} of TheTVDB can't be looked up: {error}");
    });
    found.ok()?.into_iter().next()
}

/// The series of a name, which may have its first year at the end.
pub async fn series_named(app: &App, name: &str) -> Option<Match> {
    let (base, year) = without_year(name);
    let spaceless = without_spaces(name);
    let mut searches = Vec::new();
    searches.extend(year.map(|year| vec![("query", base), ("first_air_date_year", year)]));
    searches.push(vec![("query", base)]);
    if base != name {
        searches.push(vec![("query", name)]);
    }
    searches.extend(spaceless.as_deref().map(|name| vec![("query", name)]));
    match first_found(app, "/search/tv", searches).await {
        Ok(Some(found)) => Some(found),
        Ok(None) => most_alike(app, Kind::Series, name).await,
        Err(error) => {
            tracing::warn!("a series can't be searched for: {error}");
            None
        }
    }
}

/// The film of a name, and of a year when that is known. It may turn out to be a series: some
/// apps keep short ones as films.
pub async fn film_named(app: &App, name: &str, year: Option<&str>) -> Option<(Kind, Match)> {
    let spaceless = without_spaces(name);
    let mut searches = Vec::new();
    searches.extend(year.map(|year| vec![("query", name), ("primary_release_year", year)]));
    searches.push(vec![("query", name)]);
    searches.extend(spaceless.as_deref().map(|name| vec![("query", name)]));
    match first_found(app, "/search/movie", searches).await {
        Ok(Some(found)) => return Some((Kind::Film, found)),
        Ok(None) => {}
        Err(error) => {
            tracing::warn!("a film can't be searched for: {error}");
            return None;
        }
    }
    if let Some(found) = series_named(app, name).await {
        return Some((Kind::Series, found));
    }
    let found = most_alike(app, Kind::Film, name).await;
    found.map(|found| (Kind::Film, found))
}

/// The title whose name is nearly this one: a slip of the keyboard, or a letter of another
/// script. The catalogue finds none of those itself, but it does find them among the titles that
/// share the first words.
async fn most_alike(app: &App, kind: Kind, name: &str) -> Option<Match> {
    let fields = match kind {
        Kind::Film => ["title", "original_title"],
        _ => ["name", "original_name"],
    };
    let alike = |found: &Match| {
        let names = fields.map(|field| found.get(field).and_then(Value::as_str).unwrap_or(""));
        names.map(|other| likeness(name, other))
    };
    let mut best = (0.0, None);
    for found in like(app, kind, name).await {
        let [one, other] = alike(&found);
        let score = one.max(other);
        if score > best.0 {
            best = (score, Some(found));
        }
    }
    best.1.filter(|_| best.0 >= ALIKE_ENOUGH)
}

/// The titles that a search without the last word, and one without the last two, find.
async fn like(app: &App, kind: Kind, name: &str) -> Vec<Match> {
    let path = format!("/search/{}", kind.at_tmdb().unwrap_or_default());
    let (mut query, mut found) = (name, Vec::<Match>::new());
    for _ in 0..MOST_TRIMMED {
        let Some((start, last)) = query.rsplit_once(' ') else {
            break;
        };
        if last.is_empty() || start.chars().count() < SHORTEST_SEARCH {
            break;
        }
        query = start;
        let given = [("query", query), NO_ADULTS];
        match results(app, (&path, "results"), &given).await {
            Ok(more) => add(&mut found, more),
            Err(error) => tracing::warn!("names like one can't be searched for: {error}"),
        }
    }
    found
}

/// Of a title that both searches find, the later answer counts, in the place of the first.
fn add(found: &mut Vec<Match>, more: Vec<Match>) {
    for one in more {
        match found.iter_mut().find(|known| known["id"] == one["id"]) {
            Some(known) => *known = one,
            None => found.push(one),
        }
    }
}

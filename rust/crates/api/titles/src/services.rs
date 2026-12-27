/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.040714
+ Revised: 	2026/12/27 21:29:38.613833
*/

//! The services people watch at, as the film catalogue lists them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use renar_api_shared::App;
use renar_model_titles::fields::{cut, objects};
use renar_model_titles::own_service;
use renar_outside_tmdb::{Payload, TmdbError};
use renar_platform_database::StreamingService;
use serde_json::{Map, Value};

use crate::Trouble;

const KEEP: Duration = Duration::from_hours(24);
/// How long nobody asks after the catalogue gave no answer.
const TRY_AGAIN: Duration = Duration::from_secs(30);
const LISTS: [&str; 2] = ["/watch/providers/movie", "/watch/providers/tv"];
const LONGEST_NAME: usize = 100;
/// The place of one the catalogue gives none.
const LAST: i64 = 1_000_000_000;

/// A service, with its places in the catalogue's lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// Its number there.
    pub id: i32,
    /// Its name.
    pub name: String,
    /// The file of its logo.
    pub logo_path: Option<String>,
    place: i64,
    places: HashMap<String, i64>,
}

type List = Arc<Vec<Service>>;

/// What is known of the list.
#[derive(Default)]
struct Kept {
    list: Option<(Instant, List)>,
    /// When the catalogue last gave no answer, and why.
    failed: Option<(Instant, TmdbError)>,
}

/// The list, for a day.
#[derive(Default)]
struct Memory {
    kept: Mutex<Kept>,
    /// Held by whoever asks the catalogue, so that one does.
    asking: tokio::sync::Mutex<()>,
}

/// What can be said without asking the catalogue.
enum Known {
    /// The list, or why there is none.
    Settled(Result<List, TmdbError>),
    /// A list from before, to be asked for again.
    Old(List),
    Nothing,
}

impl Memory {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self, now: Instant) -> Known {
        let kept = self.kept();
        let is_within = |since: Instant, limit| now.saturating_duration_since(since) < limit;
        let failed = kept.failed.filter(|(at, _)| is_within(*at, TRY_AGAIN));
        match (&kept.list, failed) {
            (Some((since, list)), _) if is_within(*since, KEEP) => {
                Known::Settled(Ok(Arc::clone(list)))
            }
            (Some((_, list)), Some(_)) => Known::Settled(Ok(Arc::clone(list))),
            (Some((_, list)), None) => Known::Old(Arc::clone(list)),
            (None, Some((_, error))) => Known::Settled(Err(error)),
            (None, None) => Known::Nothing,
        }
    }

    /// Asks the catalogue, or waits for whoever does and takes what they got.
    async fn ask(&self, app: &App) -> Result<List, TmdbError> {
        let _asking = self.asking.lock().await;
        if let Known::Settled(known) = self.known(Instant::now()) {
            return known;
        }
        let asked = both_lists(app).await;
        let mut kept = self.kept();
        match &asked {
            Ok(list) => {
                *kept = Kept {
                    list: Some((Instant::now(), Arc::clone(list))),
                    failed: None,
                };
            }
            Err(error) => kept.failed = Some((Instant::now(), *error)),
        }
        asked
    }
}

fn places(entry: &Map<String, Value>) -> HashMap<String, i64> {
    let places = entry.get("display_priorities").and_then(Value::as_object);
    let read = |(country, place): (&String, &Value)| Some((country.clone(), place.as_i64()?));
    places.into_iter().flatten().filter_map(read).collect()
}

/// A service of a list. One without a number or a name is passed over.
fn read(entry: &Map<String, Value>) -> Option<Service> {
    let id = i32::try_from(entry.get("provider_id")?.as_i64()?).ok()?;
    let name = cut(entry.get("provider_name")?.as_str()?.trim(), LONGEST_NAME);
    let logo = entry.get("logo_path").and_then(Value::as_str);
    Some(Service {
        id,
        name: if name.is_empty() {
            "?".to_owned()
        } else {
            name
        },
        logo_path: logo.map(str::to_owned),
        place: entry
            .get("display_priority")
            .and_then(Value::as_i64)
            .unwrap_or(LAST),
        places: places(entry),
    })
}

impl Service {
    /// The one of the two that is listed higher, with the higher place of both in each country.
    fn or(self, other: Self) -> Self {
        let mut places = self.places.clone();
        for (country, place) in &other.places {
            let known = places.entry(country.clone()).or_insert(*place);
            *known = (*place).min(*known);
        }
        let best = if other.place < self.place {
            other
        } else {
            self
        };
        Self { places, ..best }
    }

    /// Its best place in any of these countries.
    #[must_use]
    pub fn place_in(&self, countries: &[String]) -> i64 {
        let places = countries
            .iter()
            .filter_map(|country| self.places.get(country));
        places.copied().min().unwrap_or(LAST)
    }
}

/// Both lists as one, by place.
fn merged(lists: &[Payload]) -> Vec<Service> {
    let mut known: HashMap<i32, Service> = HashMap::new();
    for entry in lists.iter().flat_map(|list| objects(list.get("results"))) {
        let Some(service) = read(entry) else {
            continue;
        };
        let service = match known.remove(&service.id) {
            Some(first) => first.or(service),
            None => service,
        };
        known.insert(service.id, service);
    }
    let mut services: Vec<Service> = known.into_values().collect();
    services.sort_by(|one, other| (one.place, &one.name).cmp(&(other.place, &other.name)));
    services
}

async fn both_lists(app: &App) -> Result<List, TmdbError> {
    let mut lists = Vec::with_capacity(LISTS.len());
    for list in LISTS {
        lists.push(app.catalogues.tmdb.get(list, &[]).await?);
    }
    Ok(Arc::new(merged(&lists)))
}

/// Every service the catalogue lists, in its order. A list older than a day is given all the same and
/// asked for again meanwhile, so only the first one is ever waited for. For a while after a failure
/// nobody asks.
///
/// # Errors
///
/// When there is no list yet and the catalogue gives no answer.
pub async fn services(app: &App) -> Result<Arc<Vec<Service>>, TmdbError> {
    let memory = app.memory::<Memory>();
    match memory.known(Instant::now()) {
        Known::Settled(known) => known,
        Known::Old(list) => {
            let asker = app.clone();
            app.later(async move {
                if let Err(error) = memory.ask(&asker).await {
                    tracing::warn!("the list of streaming services stays an old one: {error}");
                }
            });
            Ok(list)
        }
        Known::Nothing => memory.ask(app).await,
    }
}

/// Makes sure that a service is stored, so a watch can name it: with `name`, or the catalogue's
/// own when that is blank. Whether it is one. One that the catalogue doesn't list is never stored,
/// so nobody can add any of their own.
///
/// # Errors
///
/// When the catalogue gives no answer, which isn't the same as not listing it.
pub async fn store_service(app: &App, (id, name): (i32, &str)) -> Result<bool, Trouble> {
    let is_stored = app.database.begin().await?.stored_service(id).await?;
    if is_stored.is_some() {
        return Ok(true);
    }
    let service = if let Some(own) = own_service(id) {
        StreamingService {
            id,
            name: own.name.to_owned(),
            logo_path: None,
        }
    } else {
        let listed = services(app).await?;
        let Some(listed) = listed.iter().find(|service| service.id == id) else {
            tracing::warn!("the film catalogue lists no service {id}");
            return Ok(false);
        };
        let name = cut(name.trim(), LONGEST_NAME);
        StreamingService {
            id,
            name: if name.is_empty() {
                listed.name.clone()
            } else {
                name
            },
            logo_path: listed.logo_path.clone(),
        }
    };
    let mut work = app.database.begin().await?;
    work.store_service(&service).await?;
    work.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is said without asking: the size of a list, `?` when it is to be asked for again.
    fn said(memory: &Memory, now: Instant) -> String {
        match memory.known(now) {
            Known::Settled(Ok(list)) => list.len().to_string(),
            Known::Settled(Err(error)) => error.to_string(),
            Known::Old(list) => format!("{}?", list.len()),
            Known::Nothing => "?".to_owned(),
        }
    }

    #[tokio::test]
    async fn an_old_list_is_given_while_it_is_asked_for_and_after_a_failure() {
        let (memory, start) = (Memory::default(), Instant::now());
        assert_eq!(said(&memory, start), "?");
        memory.kept().failed = Some((start, TmdbError::Unavailable));
        assert_eq!(said(&memory, start), TmdbError::Unavailable.to_string());
        assert_eq!(said(&memory, start + TRY_AGAIN), "?");
        memory.kept().list = Some((start, List::default()));
        // Someone asks the catalogue all this while: nobody waits for them.
        let _asking = memory.asking.lock().await;
        assert_eq!(said(&memory, start), "0");
        let next_day = start + KEEP;
        assert_eq!(said(&memory, next_day), "0?");
        memory.kept().failed = Some((next_day, TmdbError::Unavailable));
        assert_eq!(said(&memory, next_day), "0");
        assert_eq!(said(&memory, next_day + TRY_AGAIN), "0?");
    }
}

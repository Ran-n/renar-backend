/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.040714
+ Revised: 	2026/12/25 16:38:33.896379
*/

//! The services people watch at, as the film catalogue lists them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use renar_api_shared::App;
use renar_model_titles::fields::{cut, objects};
use renar_model_titles::own_service;
use renar_outside_tmdb::{Payload, TmdbError};
use renar_platform_database::StreamingService;
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use crate::Trouble;

const KEEP: Duration = Duration::from_hours(24);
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

type Kept = Option<(Instant, Arc<Vec<Service>>)>;

/// The list, for a day. Whoever finds it old asks while the others wait for the answer.
#[derive(Default)]
struct Memory(Mutex<Kept>);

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

/// Every service the catalogue lists, in its order, as it was at most a day ago.
///
/// # Errors
///
/// When it gives no answer.
pub async fn services(app: &App) -> Result<Arc<Vec<Service>>, TmdbError> {
    let memory = app.memory::<Memory>();
    let mut kept = memory.0.lock().await;
    if let Some((since, services)) = &*kept
        && since.elapsed() < KEEP
    {
        return Ok(Arc::clone(services));
    }
    let mut lists = Vec::with_capacity(LISTS.len());
    for list in LISTS {
        lists.push(app.catalogues.tmdb.get(list, &[]).await?);
    }
    let services = Arc::new(merged(&lists));
    *kept = Some((Instant::now(), Arc::clone(&services)));
    Ok(services)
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

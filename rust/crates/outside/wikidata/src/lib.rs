/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.542441
+ Revised: 	2026/12/25 16:38:43.911388
*/

//! Wikidata (<https://www.wikidata.org>), which knows the films and series that are based on a
//! book, and the books a film or series is based on.
//!
//! Its query service asks for few queries at once and for clients that say who they are. A failure
//! is always an error: an outage must not read as "nothing is based on it".

mod queries;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use renar_model_titles::{Closeness, Kind};
use renar_outside_http::{Cache, Client, Extras, Redirects, Reply};
use serde_json::Value;
use tokio::sync::Semaphore;

pub use queries::is_item;

const SERVICE: &str = "https://query.wikidata.org/sparql";
const WAIT: Duration = Duration::from_secs(10);
/// How long a question waits for its turn: whoever is before it may be trying again and again.
const TURN_WAIT: Duration = Duration::from_secs(15);
const AT_ONCE: usize = 2;
const KEEP: Duration = Duration::from_hours(6);
const MOST_KEPT: usize = 512;

/// It can't be reached, takes too long, or answers nonsense.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Wikidata is unavailable")]
pub struct WikidataUnavailable;

/// A row of an answer: the values by their names.
type Row = HashMap<String, String>;
type Result<T> = std::result::Result<T, WikidataUnavailable>;

/// What it names, each once and with how close it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Links<T> {
    /// Them.
    pub found: Vec<(T, Closeness)>,
    /// Whether there are more than an answer holds: those that are missing are then unknown, not
    /// gone.
    pub is_cut: bool,
}

/// See the module.
pub struct Wikidata {
    client: Client,
    service: String,
    agent: String,
    turns: Semaphore,
    answers: Cache<String, Arc<Vec<Row>>>,
}

fn row(cells: &Value) -> Option<Row> {
    let cells = cells.as_object()?.iter();
    let value = |(name, cell): (&String, &Value)| {
        let value = cell.get("value")?.as_str()?;
        Some((name.clone(), value.to_owned()))
    };
    Some(cells.filter_map(value).collect())
}

fn rows(reply: &Reply) -> Result<Vec<Row>> {
    if reply.status != 200 {
        tracing::warn!("Wikidata answered HTTP {}", reply.status);
        return Err(WikidataUnavailable);
    }
    let answer = reply.json();
    let found = answer
        .as_ref()
        .and_then(|answer| answer.pointer("/results/bindings"));
    let Some(found) = found.and_then(Value::as_array) else {
        tracing::warn!("Wikidata sent an answer without results");
        return Err(WikidataUnavailable);
    };
    Ok(found.iter().filter_map(row).collect())
}

/// Keeps the closest link of each thing, in the order they came.
fn closest<T: PartialEq>(named: impl Iterator<Item = (T, Closeness)>) -> Vec<(T, Closeness)> {
    let mut found: Vec<(T, Closeness)> = Vec::new();
    for (thing, link) in named {
        match found.iter_mut().find(|(known, _)| *known == thing) {
            Some((_, known)) => *known = link.min(*known),
            None => found.push((thing, link)),
        }
    }
    found
}

fn closeness(row: &Row) -> Option<Closeness> {
    Closeness::named(row.get("match")?)
}

fn catalogue_number(text: &str) -> Option<i32> {
    let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
    let number = text.parse().ok().filter(|_| is_number);
    number.filter(|number| *number > 0)
}

impl Wikidata {
    /// The real one. `agent` says who asks.
    #[must_use]
    pub fn new(agent: String) -> Self {
        Self::at(SERVICE, agent)
    }

    /// One at another address.
    #[must_use]
    pub fn at(service: &str, agent: String) -> Self {
        Self {
            client: Client::new(WAIT, Redirects::Given),
            service: service.to_owned(),
            agent,
            turns: Semaphore::new(AT_ONCE),
            answers: Cache::new(KEEP, MOST_KEPT),
        }
    }

    async fn ask(&self, query: &str) -> Result<Arc<Vec<Row>>> {
        if let Some(kept) = self.answers.get(query) {
            return Ok(kept);
        }
        let turn = tokio::time::timeout(TURN_WAIT, self.turns.acquire()).await;
        let Ok(Ok(turn)) = turn else {
            tracing::warn!("Wikidata had no turn free in {TURN_WAIT:?}");
            return Err(WikidataUnavailable);
        };
        let extras = Extras {
            query: &[("query", query), ("format", "json")],
            headers: &[
                ("user-agent", self.agent.as_str()),
                ("accept", "application/sparql-results+json"),
            ],
        };
        let asked = self
            .client
            .get_insisting(("Wikidata", &self.service, ""), extras);
        let reply = asked.await.map_err(|error| {
            tracing::warn!("Wikidata can't be reached: {error}");
            WikidataUnavailable
        })?;
        drop(turn);
        let rows = Arc::new(rows(&reply)?);
        self.answers.put(query.to_owned(), Arc::clone(&rows));
        Ok(rows)
    }

    /// The films and series based on a book, by their kind and their number at the film catalogue.
    ///
    /// # Errors
    ///
    /// [`WikidataUnavailable`], also when `work` isn't an id of Open Library: it names nothing.
    pub async fn screens_of_book(&self, work: &str) -> Result<Links<(Kind, i32)>> {
        let query = queries::screens_of_book(work).ok_or(WikidataUnavailable)?;
        let rows = self.ask(&query).await?;
        let named = rows.iter().flat_map(|row| {
            let of = |kind, name: &str| {
                let number = catalogue_number(row.get(name)?)?;
                Some(((kind, number), closeness(row)?))
            };
            [of(Kind::Film, "movie"), of(Kind::Series, "tv")]
        });
        Ok(Links {
            found: closest(named.flatten()),
            is_cut: rows.len() >= queries::ROW_LIMIT,
        })
    }

    /// The books that a film or series is based on, by their ids at Open Library. `item` is what
    /// Wikidata calls the film or series.
    ///
    /// # Errors
    ///
    /// [`WikidataUnavailable`], also when `item` isn't an item.
    pub async fn books_of_screen(&self, item: &str) -> Result<Links<String>> {
        let query = queries::books_of_screen(item).ok_or(WikidataUnavailable)?;
        let rows = self.ask(&query).await?;
        let named = rows.iter().filter_map(|row| {
            let work = row.get("work").filter(|work| queries::is_work(work))?;
            Some((work.clone(), closeness(row)?))
        });
        Ok(Links {
            found: closest(named),
            is_cut: rows.len() >= queries::ROW_LIMIT,
        })
    }
}

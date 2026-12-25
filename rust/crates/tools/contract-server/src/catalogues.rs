/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:08.568704
+ Revised: 	2026/12/25 16:38:51.116246
*/

//! Stand-ins for the catalogues, on ports of this PC, that know the made-up films, series and
//! books of `tests/contract/catalogue.py`.
//!
//! `answers.json` holds what the recorded server was told (`rust/scripts/outside_answers.py`
//! writes it). Only a search is worked out here, by the same rule: a text within the name.

use std::collections::HashMap;
use std::error::Error;
use std::io;
use std::sync::Arc;

use data_encoding::BASE64;
use renar_api_shared::Catalogues;
use renar_fake_service::{Canned, FakeService, Received};
use renar_outside_open_library::OpenLibrary;
use renar_outside_tmdb::Tmdb;
use renar_outside_tvdb::Tvdb;
use renar_outside_wikidata::Wikidata;
use renar_platform_settings::Settings;
use serde::Deserialize;
use serde_json::{Value, json};

const ANSWERS: &str = include_str!("../answers.json");
/// Where a request to a service without a stand-in goes: a port nothing listens on.
pub const NOWHERE: &str = "http://127.0.0.1:9";
const AGENT: &str = "Renar/contract";
const PNG: &str = "image/png";

/// What the film catalogue knows.
#[derive(Deserialize)]
struct Films {
    paths: HashMap<String, Value>,
    search: HashMap<String, Vec<Value>>,
    /// The pictures by file, in base 64.
    pictures: HashMap<String, String>,
}

/// What the book catalogue knows.
#[derive(Deserialize)]
struct Books {
    paths: HashMap<String, Value>,
    search: Vec<Value>,
    /// The covers by number, in base 64.
    covers: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Answers {
    films: Films,
    books: Books,
    /// Wikidata's rows by the work or the item that a query names.
    links: HashMap<String, Value>,
}

fn missing() -> Canned {
    Canned::new(404, "text/plain; charset=utf-8", "Not found")
}

fn picture(written: Option<&String>) -> Canned {
    let bytes = written.and_then(|written| BASE64.decode(written.as_bytes()).ok());
    bytes.map_or_else(missing, |bytes| Canned::new(200, PNG, bytes))
}

/// Whether a record's name holds a text, whatever its capitals.
fn is_named(record: &Value, text: &str) -> bool {
    let name = record.get("title").or_else(|| record.get("name"));
    let name = name.and_then(Value::as_str).unwrap_or_default();
    name.to_lowercase().contains(&text.to_lowercase())
}

impl Films {
    /// The catalogue finds nothing for a search without words.
    fn found(&self, kind: &str, text: &str) -> Option<Canned> {
        let known = self.search.get(kind)?.iter();
        let found: Vec<&Value> = known
            .filter(|record| !text.is_empty() && is_named(record, text))
            .collect();
        Some(Canned::json(
            200,
            &json!({"page": 1, "total_pages": 1, "total_results": found.len(), "results": found}),
        ))
    }

    fn told(&self, asked: &Received) -> Canned {
        let search = asked.path.strip_prefix("/search/");
        let found = search.and_then(|kind| self.found(kind, asked.asked("query")));
        let known = || Some(Canned::json(200, self.paths.get(&asked.path)?));
        let missing = json!({
            "success": false,
            "status_code": 34,
            "status_message": "The resource you requested could not be found.",
        });
        found
            .or_else(known)
            .unwrap_or_else(|| Canned::json(404, &missing))
    }

    /// `/w500/amber-film.png`: every size is the same picture.
    fn picture(&self, asked: &Received) -> Canned {
        let file = asked.path.get(1..).and_then(|path| path.find('/'));
        picture(file.and_then(|end| self.pictures.get(&asked.path[end + 1..])))
    }
}

impl Books {
    fn found(&self, text: &str) -> Canned {
        let is_found = |record: &&Value| match text.strip_prefix("key:") {
            Some(key) => record.get("key").and_then(Value::as_str) == Some(key),
            None => is_named(record, text),
        };
        let found: Vec<&Value> = self.search.iter().filter(is_found).collect();
        Canned::json(200, &json!({"numFound": found.len(), "docs": found}))
    }

    fn told(&self, asked: &Received) -> Canned {
        if asked.path == "/search.json" {
            return self.found(asked.asked("q"));
        }
        let known = self.paths.get(&asked.path);
        known.map_or_else(missing, |body| Canned::json(200, body))
    }

    /// `/9101-L.jpg`
    fn cover(&self, asked: &Received) -> Canned {
        let name = asked.path.trim_start_matches('/').split_once('-');
        let number = name.filter(|(_, size)| ["S.jpg", "M.jpg", "L.jpg"].contains(size));
        picture(number.and_then(|(number, _)| self.covers.get(number)))
    }
}

/// The rows of whatever a query names, as a whole word; none for anything else, as Wikidata has
/// for a book nobody filmed.
fn linked(links: &HashMap<String, Value>, asked: &Received) -> Canned {
    let mut words = asked
        .asked("query")
        .split(|char: char| !char.is_ascii_alphanumeric());
    let rows = words.find_map(|word| links.get(word));
    let rows = rows.cloned().unwrap_or_else(|| json!([]));
    let body = json!({"head": {"vars": []}, "results": {"bindings": rows}});
    Canned::json(200, &body)
}

/// See the module.
pub struct StandIns {
    films: FakeService,
    pictures: FakeService,
    books: FakeService,
    covers: FakeService,
    links: FakeService,
}

impl StandIns {
    /// Starts them.
    ///
    /// # Errors
    ///
    /// When one gets no port.
    pub async fn start() -> Result<Self, Box<dyn Error>> {
        let answers: Arc<Answers> = Arc::new(serde_json::from_str(ANSWERS)?);
        Ok(Self {
            films: stand_in(&answers, |known, asked| known.films.told(asked)).await?,
            pictures: stand_in(&answers, |known, asked| known.films.picture(asked)).await?,
            books: stand_in(&answers, |known, asked| known.books.told(asked)).await?,
            covers: stand_in(&answers, |known, asked| known.books.cover(asked)).await?,
            links: stand_in(&answers, |known, asked| linked(&known.links, asked)).await?,
        })
    }

    /// Clients that ask them and remember nothing yet.
    pub fn catalogues(&self, settings: &Settings) -> Catalogues {
        for service in [
            &self.films,
            &self.pictures,
            &self.books,
            &self.covers,
            &self.links,
        ] {
            // Nobody asks what they were asked; it would only pile up.
            drop(service.received());
        }
        let films = (self.films.address(), self.pictures.address());
        let books = (self.books.address(), self.covers.address());
        Catalogues {
            tmdb: Tmdb::at(films, settings.tmdb_api_key.clone()),
            tvdb: Tvdb::at((NOWHERE, NOWHERE), settings.tvdb_api_key.clone()),
            open_library: OpenLibrary::at(books, AGENT.to_owned()),
            wikidata: Wikidata::at(self.links.address(), AGENT.to_owned()),
        }
    }
}

async fn stand_in(
    answers: &Arc<Answers>,
    tell: fn(&Answers, &Received) -> Canned,
) -> io::Result<FakeService> {
    let answers = Arc::clone(answers);
    FakeService::start(move |asked| tell(&answers, asked)).await
}

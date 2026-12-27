/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:04.130824
+ Revised: 	2026/12/27 02:03:32.178011
*/

//! The book catalogue, Open Library (<https://openlibrary.org>). It needs no key and asks its
//! clients to say who they are.
//!
//! Its answers come as [`Book`]s and [`Edition`]s. A failure is always an error, never an empty
//! answer that would look like "nothing found".

mod answer;
mod read;

use std::sync::Arc;
use std::time::Duration;

use renar_model_titles::{Book, Edition};
use renar_outside_http::{
    Bytes, Cache, Client, Extras, LARGEST_PICTURE, NoPicture, Redirects, picture_of,
};
use serde_json::{Map, Value};

pub use answer::{CoverSize, OpenLibraryError, Period};
use answer::{Result, body, list};

const SITE: &str = "https://openlibrary.org";
const COVERS: &str = "https://covers.openlibrary.org/b/id";
const SERVICE: &str = "Open Library";
const WAIT: Duration = Duration::from_secs(15);
const KEEP: Duration = Duration::from_hours(6);
const MOST_KEPT: usize = 1024;
/// A list of a thousand editions takes far more room than any other answer.
const MOST_LISTS_KEPT: usize = 64;
/// The most works a list has.
const LIST_LIMIT: &str = "20";
/// The most editions read of one work, in one request. A few works have thousands; the first
/// thousand stand for them.
pub const MOST_EDITIONS: i64 = 1000;
/// What is asked of a work in a list.
const FIELDS: &str =
    "key,title,author_name,author_key,first_publish_year,cover_i,number_of_pages_median,language";

const OF_A_LIST: [(&str, &str); 1] = [("limit", LIST_LIMIT)];

type Record = Arc<Map<String, Value>>;

/// See the module.
pub struct OpenLibrary {
    client: Client,
    /// Covers have connections of their own, as the film catalogue's pictures do.
    pictures: Client,
    site: String,
    covers: String,
    agent: String,
    answers: Cache<String, Record>,
    editions: Cache<String, Arc<Vec<Edition>>>,
}

impl OpenLibrary {
    /// The real one. `agent` says who asks.
    #[must_use]
    pub fn new(agent: String) -> Self {
        Self::at((SITE, COVERS), agent)
    }

    /// One whose records and covers are at other addresses.
    #[must_use]
    pub fn at((site, covers): (&str, &str), agent: String) -> Self {
        // An ISBN leads to its edition, and a cover to where it is kept.
        let client = || Client::new(WAIT, Redirects::Followed);
        Self {
            client: client(),
            pictures: client().at_most(LARGEST_PICTURE),
            site: site.to_owned(),
            covers: covers.to_owned(),
            agent,
            answers: Cache::new(KEEP, MOST_KEPT),
            editions: Cache::new(KEEP, MOST_LISTS_KEPT),
        }
    }

    async fn ask(&self, path: &str, query: &[(&str, &str)]) -> Result<Map<String, Value>> {
        let headers = [("user-agent", self.agent.as_str())];
        let extras = Extras {
            query,
            headers: &headers,
        };
        let asked = self
            .client
            .get_insisting((SERVICE, &self.site, path), extras);
        let reply = asked.await.map_err(|error| {
            tracing::warn!("Open Library can't be reached for {path}: {error}");
            OpenLibraryError::Unavailable
        })?;
        body(path, &reply)
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Record> {
        let key = format!("{path} {query:?}");
        if let Some(kept) = self.answers.get(&key) {
            return Ok(kept);
        }
        self.renew(path, query).await
    }

    /// Asks also when an answer is kept, which the new one then replaces; when none comes, it stays.
    async fn renew(&self, path: &str, query: &[(&str, &str)]) -> Result<Record> {
        let key = format!("{path} {query:?}");
        let answer = Arc::new(self.ask(path, query).await?);
        self.answers.put(key, Arc::clone(&answer));
        Ok(answer)
    }

    /// Books that match a text, those with editions in `language` first.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError::Unavailable`].
    pub async fn search(&self, text: &str, language: &str) -> Result<Vec<Book>> {
        let path = "/search.json";
        let query = [
            ("q", text),
            ("fields", FIELDS),
            ("limit", LIST_LIMIT),
            ("lang", language),
        ];
        let answer = self.get(path, &query).await?;
        Ok(read::books(list(&answer, "docs", path)?))
    }

    /// The books read most.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError::Unavailable`].
    pub async fn trending(&self, period: Period) -> Result<Vec<Book>> {
        let path = period.path();
        let answer = self.get(path, &OF_A_LIST).await?;
        Ok(read::books(list(&answer, "works", path)?))
    }

    /// Asks for the books read most ahead of time: Open Library takes seconds for them.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError`]; what was kept stays for the rest of its six hours.
    pub async fn renew_trending(&self, period: Period) -> Result<()> {
        self.renew(period.path(), &OF_A_LIST).await.map(drop)
    }

    /// The record of a work and its id. One that was joined to another leads there.
    async fn work_record(&self, id: &str) -> Result<(String, Record)> {
        let record = self.get(&format!("/works/{id}.json"), &[]).await?;
        if !read::is_redirect(&record) {
            return Ok((id.to_owned(), record));
        }
        let target = read::work_id(record.get("location")).filter(|target| target != id);
        let target = target.ok_or(OpenLibraryError::NotFound)?;
        tracing::info!("Open Library's work {id} is now {target}");
        let record = self.get(&format!("/works/{target}.json"), &[]).await?;
        Ok((target, record))
    }

    /// A work with all that is known of it. Its id may be another than the one asked for: that of
    /// the work it was joined to.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError`].
    pub async fn work(&self, id: &str, language: &str) -> Result<Book> {
        let (id, record) = self.work_record(id).await?;
        let wanted = format!("key:/works/{id}");
        let query = [
            ("q", wanted.as_str()),
            ("fields", FIELDS),
            ("limit", "1"),
            ("lang", language),
        ];
        let found = self.get("/search.json", &query).await?;
        Ok(read::work(&id, &record, &found))
    }

    /// The editions of a work, in Open Library's order.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError`].
    pub async fn editions(&self, work: &str) -> Result<Arc<Vec<Edition>>> {
        if let Some(kept) = self.editions.get(work) {
            return Ok(kept);
        }
        let path = format!("/works/{work}/editions.json");
        let limit = MOST_EDITIONS.to_string();
        let answer = self.ask(&path, &[("limit", &limit)]).await?;
        let records = list(&answer, "entries", &path)?;
        let editions = records.iter().filter_map(Value::as_object);
        let editions = Arc::new(editions.filter_map(read::edition).collect::<Vec<_>>());
        self.editions.put(work.to_owned(), Arc::clone(&editions));
        Ok(editions)
    }

    /// An edition by its id.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError`].
    pub async fn edition(&self, id: &str) -> Result<Edition> {
        self.one_edition(&format!("/books/{id}.json")).await
    }

    /// The edition with an ISBN of thirteen digits.
    ///
    /// # Errors
    ///
    /// [`OpenLibraryError`].
    pub async fn edition_by_isbn(&self, isbn: &str) -> Result<Edition> {
        self.one_edition(&format!("/isbn/{isbn}.json")).await
    }

    async fn one_edition(&self, path: &str) -> Result<Edition> {
        let record = self.get(path, &[]).await?;
        read::edition(&record).ok_or(OpenLibraryError::NotFound)
    }

    /// A cover's bytes.
    ///
    /// # Errors
    ///
    /// When there is none to be had. A service that can't be reached counts as one that failed.
    pub async fn cover(&self, id: i32, size: CoverSize) -> std::result::Result<Bytes, NoPicture> {
        let path = format!("/{id}-{}.jpg", size.letter());
        let headers = [("user-agent", self.agent.as_str())];
        let extras = Extras {
            // Without this a missing cover is a blank picture.
            query: &[("default", "false")],
            headers: &headers,
        };
        let what = (SERVICE, self.covers.as_str(), path.as_str());
        let answer = self.pictures.get_insisting(what, extras).await;
        picture_of(&format!("cover {path}"), answer).map_err(|why| match why {
            NoPicture::NotReached => NoPicture::Refused,
            other => other,
        })
    }
}

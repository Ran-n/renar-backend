/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:04.549309
+ Revised: 	2026/12/25 16:38:40.238452
*/

//! The film catalogue, `TMDB` (<https://www.themoviedb.org>): films, series, people and their
//! pictures. Its answers are kept in memory for six hours; keeping them longer is the database's.

use std::sync::Arc;
use std::time::Duration;

use renar_model_titles::IMAGE_BASE;
use renar_outside_http::{
    Bytes, Cache, Client, Extras, LARGEST_PICTURE, NoPicture, Redirects, Reply,
};
use renar_platform_settings::Secret;
use serde_json::{Map, Value};

const API: &str = "https://api.themoviedb.org/3";
const WAIT: Duration = Duration::from_secs(15);
const KEEP: Duration = Duration::from_hours(6);
const MOST_KEPT: usize = 2048;
/// A key of the newer kind is a signed token, which goes in a header.
const TOKEN_START: &str = "eyJ";
/// What a details request asks besides: it then serves the page of the credits too.
pub const DETAILS_EXTRAS: &str = "external_ids,credits";

/// An answer: always an object.
pub type Payload = Arc<Map<String, Value>>;

/// Why there is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TmdbError {
    /// This server has no key for it.
    #[error("the film catalogue has no key")]
    NotConfigured,
    /// It knows no such thing.
    #[error("the film catalogue has no such thing")]
    NotFound,
    /// It can't be reached, or answers nonsense.
    #[error("the film catalogue is unavailable")]
    Unavailable,
}

/// See the module.
pub struct Tmdb {
    client: Client,
    /// Pictures have connections of their own: a screen full of posters must not hold up a search.
    pictures: Client,
    api: String,
    images: String,
    key: Secret,
    answers: Cache<String, Payload>,
}

fn cache_key(path: &str, query: &[(&str, &str)]) -> String {
    let mut query = query.to_vec();
    query.sort_unstable();
    format!("{path} {query:?}")
}

fn read(path: &str, reply: &Reply) -> Result<Payload, TmdbError> {
    match reply.status {
        200 => {}
        404 => return Err(TmdbError::NotFound),
        401 => {
            tracing::error!("the film catalogue refuses the key, for {path}");
            return Err(TmdbError::Unavailable);
        }
        status => {
            tracing::warn!("the film catalogue answered HTTP {status} for {path}");
            return Err(TmdbError::Unavailable);
        }
    }
    let Some(Value::Object(answer)) = reply.json() else {
        tracing::warn!("the film catalogue answered no JSON object for {path}");
        return Err(TmdbError::Unavailable);
    };
    Ok(Arc::new(answer))
}

impl Tmdb {
    /// The real one, asked with this key.
    #[must_use]
    pub fn new(key: Secret) -> Self {
        Self::at((API, IMAGE_BASE), key)
    }

    /// One whose API and pictures are at other addresses.
    #[must_use]
    pub fn at((api, images): (&str, &str), key: Secret) -> Self {
        Self {
            client: Client::new(WAIT, Redirects::Given),
            pictures: Client::new(WAIT, Redirects::Given).at_most(LARGEST_PICTURE),
            api: api.to_owned(),
            images: images.to_owned(),
            key,
            answers: Cache::new(KEEP, MOST_KEPT),
        }
    }

    /// What it answers at a path, which may be a few hours old.
    ///
    /// # Errors
    ///
    /// [`TmdbError`].
    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Payload, TmdbError> {
        self.require_key()?;
        let key = cache_key(path, query);
        if let Some(kept) = self.answers.get(&key) {
            return Ok(kept);
        }
        let answer = self.get_anew(path, query).await?;
        self.answers.put(key, Arc::clone(&answer));
        Ok(answer)
    }

    /// What it answers now. The answer isn't kept.
    ///
    /// # Errors
    ///
    /// [`TmdbError`].
    pub async fn get_anew(&self, path: &str, query: &[(&str, &str)]) -> Result<Payload, TmdbError> {
        self.require_key()?;
        let key = self.key.expose();
        let bearer = format!("Bearer {key}");
        let mut query = query.to_vec();
        let mut headers = Vec::new();
        if key.starts_with(TOKEN_START) {
            headers.push(("authorization", bearer.as_str()));
        } else {
            query.push(("api_key", key));
        }
        let extras = Extras {
            query: &query,
            headers: &headers,
        };
        let asked = self.client.get_insisting(("TMDB", &self.api, path), extras);
        let reply = asked.await.map_err(|error| {
            tracing::warn!("the film catalogue can't be reached for {path}: {error}");
            TmdbError::Unavailable
        })?;
        read(path, &reply)
    }

    fn require_key(&self) -> Result<(), TmdbError> {
        if self.key.expose().is_empty() {
            tracing::error!("the film catalogue has no key: set TMDB_API_KEY");
            return Err(TmdbError::NotConfigured);
        }
        Ok(())
    }

    /// A picture's bytes: `size` as in `w500`, `file` as in `/abc.jpg`.
    ///
    /// # Errors
    ///
    /// When there is none to be had.
    pub async fn picture(&self, size: &str, file: &str) -> Result<Bytes, NoPicture> {
        let address = format!("{}/{size}{file}", self.images);
        self.pictures.picture(&address).await
    }
}

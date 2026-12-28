/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:04.549309
+ Revised: 	2026/12/28 08:29:12.445176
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
/// The memory of all the answers that are kept, in bytes. The details of a series with a large cast
/// take a hundred times what a search does, so their number alone says little.
const HEAVIEST_KEPT: usize = 32 * 1024 * 1024;
/// What a field of an object takes besides its name and its value: the text's own place, its hash and
/// its line in the index.
const FIELD: usize = size_of::<String>() + 2 * size_of::<usize>();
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

/// About how much memory an answer takes. It is walked through once, which costs far less than
/// reading it did.
fn weight(answer: &Map<String, Value>) -> usize {
    let mut left: Vec<&Value> = Vec::new();
    let mut weight = 0;
    let mut open = Some(answer);
    loop {
        if let Some(object) = open.take() {
            for (name, value) in object {
                weight += FIELD + name.len();
                left.push(value);
            }
        }
        let Some(value) = left.pop() else {
            return weight;
        };
        weight += size_of::<Value>();
        match value {
            Value::Object(object) => open = Some(object),
            Value::Array(values) => left.extend(values),
            Value::String(text) => weight += text.len(),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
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
            answers: Cache::new(KEEP, MOST_KEPT).weighing_at_most(HEAVIEST_KEPT),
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
        let weight = weight(&answer);
        self.answers
            .put_weighing(key, (Arc::clone(&answer), weight));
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

    /// The same for who can wait: asked again like any other question when that may help.
    ///
    /// # Errors
    ///
    /// When there is none to be had.
    pub async fn picture_insisting(&self, size: &str, file: &str) -> Result<Bytes, NoPicture> {
        let path = format!("/{size}{file}");
        let from = ("TMDB's pictures", self.images.as_str(), path.as_str());
        self.pictures.picture_insisting(from).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::weight;

    #[test]
    fn an_answer_weighs_at_least_its_text_and_all_that_is_in_it() {
        let person = json!({"id": 1, "name": "Ada", "roles": [{"character": "The keeper"}]});
        let of = |count: usize| {
            let answer = json!({"cast": vec![person.clone(); count]});
            let text = answer.to_string().len();
            let Value::Object(answer) = answer else {
                panic!("an object")
            };
            (weight(&answer), text)
        };
        let ((one, _), (many, text)) = (of(1), of(1001));
        assert!(many > text, "{many} for a text of {text}");
        let (each, rest) = ((many - one) / 1000, (many - one) % 1000);
        assert_eq!((one > each, rest), (true, 0), "each person counts");
    }
}

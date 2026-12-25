/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.096697
+ Revised: 	2026/12/25 16:38:40.586506
*/

//! `TheTVDB` (<https://thetvdb.com>), for the series the film catalogue doesn't have.
//!
//! It is only ever a help: without a key, or when it fails, it just has nothing to say.

mod read;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use renar_outside_http::{
    Bytes, Client, Extras, LARGEST_PICTURE, NoPicture, Redirects, Reply, Unanswered,
};
use renar_platform_settings::Secret;
use serde_json::{Map, Value, json};

pub use read::{Series, SeriesEpisode, series_id};

const API: &str = "https://api4.thetvdb.com/v4";
const ARTWORK: &str = "https://artworks.thetvdb.com/";
const SERVICE: &str = "TheTVDB";
const WAIT: Duration = Duration::from_secs(15);
/// A session lasts about a month there.
const SESSION: Duration = Duration::from_hours(20 * 24);
/// After a failed sign-in it isn't asked for one again for this long.
const PAUSE: Duration = Duration::from_mins(1);

#[derive(Default)]
struct Session {
    token: Option<(String, Instant)>,
    failed: Option<Instant>,
}

/// See the module.
pub struct Tvdb {
    client: Client,
    pictures: Client,
    api: String,
    artwork: String,
    key: Secret,
    session: Mutex<Session>,
    /// One sign-in at a time; whoever waits uses what it gives.
    turn: tokio::sync::Mutex<()>,
}

/// What a session has for a caller whose token `rejected` was just refused, if there was one.
enum Standing {
    Token(String),
    Failed,
    None,
}

impl Tvdb {
    /// The real one, asked with this key.
    #[must_use]
    pub fn new(key: Secret) -> Self {
        Self::at((API, ARTWORK), key)
    }

    /// One whose API and pictures are at other addresses.
    #[must_use]
    pub fn at((api, artwork): (&str, &str), key: Secret) -> Self {
        Self {
            client: Client::new(WAIT, Redirects::Given),
            pictures: Client::new(WAIT, Redirects::Given).at_most(LARGEST_PICTURE),
            api: api.to_owned(),
            artwork: artwork.to_owned(),
            key,
            session: Mutex::default(),
            turn: tokio::sync::Mutex::default(),
        }
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn standing(&self, rejected: Option<&str>) -> Standing {
        let session = self.session();
        let usable = session
            .token
            .as_ref()
            .filter(|(token, since)| since.elapsed() < SESSION && Some(token.as_str()) != rejected);
        if let Some((token, _)) = usable {
            Standing::Token(token.clone())
        } else if session
            .failed
            .is_some_and(|failed| failed.elapsed() < PAUSE)
        {
            Standing::Failed
        } else {
            Standing::None
        }
    }

    /// A token that can be used, signing in when there is none.
    async fn token(&self, rejected: Option<&str>) -> Option<String> {
        if self.key.is_empty() {
            return None;
        }
        if let Standing::Token(token) = self.standing(rejected) {
            return Some(token);
        }
        let _turn = self.turn.lock().await;
        // Someone else may have signed in, or failed to, meanwhile.
        match self.standing(rejected) {
            Standing::Token(token) => Some(token),
            Standing::Failed => None,
            Standing::None => self.sign_in().await,
        }
    }

    async fn sign_in(&self) -> Option<String> {
        let body = json!({ "apikey": self.key.expose() });
        let asked = self
            .client
            .post_insisting((SERVICE, &self.api, "/login"), &body)
            .await;
        let token = match asked {
            Ok(reply) if reply.is_ok() => reply
                .json()
                .and_then(|answer| Some(answer.pointer("/data/token")?.as_str()?.to_owned())),
            Ok(reply) => {
                tracing::warn!("TheTVDB answered HTTP {} to a sign-in", reply.status);
                None
            }
            Err(error) => {
                tracing::warn!("TheTVDB can't be reached: {error}");
                None
            }
        };
        let mut session = self.session();
        if let Some(token) = &token {
            session.token = Some((token.clone(), Instant::now()));
        } else {
            tracing::warn!("signing in to TheTVDB failed; it isn't tried again for {PAUSE:?}");
            session.failed = Some(Instant::now());
        }
        token
    }

    async fn ask(
        &self,
        (path, query): (&str, &[(&str, &str)]),
        token: &str,
    ) -> Result<Reply, Unanswered> {
        let bearer = format!("Bearer {token}");
        let headers = [("authorization", bearer.as_str())];
        let extras = Extras {
            query,
            headers: &headers,
        };
        self.client
            .get_insisting((SERVICE, &self.api, path), extras)
            .await
    }

    /// The record at a path; none for whatever reason, which is logged.
    async fn record(&self, path: &str, query: &[(&str, &str)]) -> Option<Map<String, Value>> {
        let token = self.token(None).await?;
        let mut answer = self.ask((path, query), &token).await;
        if answer.as_ref().is_ok_and(|reply| reply.status == 401) {
            let token = self.token(Some(&token)).await?;
            answer = self.ask((path, query), &token).await;
        }
        let reply = answer
            .inspect_err(|error| tracing::warn!("TheTVDB can't be reached for {path}: {error}"))
            .ok()?;
        if reply.status != 200 {
            tracing::warn!("TheTVDB answered HTTP {} for {path}", reply.status);
            return None;
        }
        match reply.json() {
            Some(Value::Object(mut answer)) => match answer.remove("data") {
                Some(Value::Object(record)) => Some(record),
                _ => read::nothing(path),
            },
            _ => read::nothing(path),
        }
    }

    /// What it knows of a series.
    pub async fn series(&self, id: i32) -> Option<Series> {
        let record = self.record(&format!("/series/{id}/extended"), &[]).await?;
        Some(read::series(&record))
    }

    /// The episodes of a series, the first few hundred: whoever has more gets the rest once the
    /// film catalogue knows the series.
    pub async fn episodes(&self, id: i32) -> Vec<SeriesEpisode> {
        let path = format!("/series/{id}/episodes/default");
        let record = self.record(&path, &[("page", "0")]).await;
        record
            .map(|record| read::episodes(&record))
            .unwrap_or_default()
    }

    /// The picture at one of its addresses, as a title has it stored.
    ///
    /// # Errors
    ///
    /// When there is none to be had.
    pub async fn picture(&self, stored: &str) -> Result<Bytes, NoPicture> {
        let file = stored.strip_prefix(ARTWORK).ok_or(NoPicture::Missing)?;
        self.pictures
            .picture(&format!("{}{file}", self.artwork))
            .await
    }
}

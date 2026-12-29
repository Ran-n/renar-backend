/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:21:41.822013
+ Revised: 	2026/12/29 17:16:36.502745
*/

//! Where it shows that an episode got out before its air date: when somebody uploaded subtitles for it
//! (`OpenSubtitles`, <https://opensubtitles.com>), and when it was listed as released (xREL,
//! <https://www.xrel.to>).
//!
//! They are only ever asked through a SOCKS5 proxy that also resolves their names: without one there is
//! no [`Leaks`], and nothing falls back to a direct connection. Of an answer only the moment, the episode
//! and a number for who it was are read. No name of a release or of a person leaves this crate, also not
//! to the log.

mod madrid;
mod read;
mod service;

use std::time::Duration;

use renar_model_library::Sign;
use renar_outside_http::{BadProxy, Client};
use renar_platform_settings::LeakSettings;

use service::Service;

const SUBTITLES: &str = "https://api.opensubtitles.com/api/v1";
const RELEASES: &str = "https://api.xrel.to/v2";
/// A proxy may be slow.
const WAIT: Duration = Duration::from_secs(45);
const SUBTITLES_GAP: Duration = Duration::from_secs(1);
/// It takes 2 searches in 5 seconds and 900 requests an hour, whichever is less.
const RELEASES_GAP: Duration = Duration::from_millis(4100);
/// The most releases of each kind in one answer.
const MOST_RELEASES: usize = 100;

/// Why nothing can be asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotSetUp {
    /// There is no proxy.
    #[error("LEAKS_PROXY_URL isn't set, and nothing is asked without a proxy")]
    NoProxy,
    /// The proxy can't be one.
    #[error("LEAKS_PROXY_URL can't be used: {0}")]
    BadProxy(#[from] BadProxy),
    /// There is nobody to ask.
    #[error("there is no OPENSUBTITLES_API_KEY, and XREL_ENABLED is off")]
    NoSource,
}

/// The episodes of a season to look for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted<'a> {
    /// The series's number at `IMDb`, as `tt0123456`.
    pub imdb_id: &'a str,
    /// Its name.
    pub title: &'a str,
    /// The season.
    pub season: i32,
    /// The numbers of the episodes.
    pub episodes: &'a [i32],
}

/// What was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The signs, each with the number of its episode in the season. They may be of other ones too.
    pub signs: Vec<(i32, Sign)>,
    /// Whether everybody answered.
    pub is_whole: bool,
}

/// See the module.
pub struct Leaks {
    subtitles: Option<Service>,
    releases: Option<Service>,
    key: renar_platform_settings::Secret,
    agent: String,
}

impl Leaks {
    /// The real services, as far as the settings have them. `agent` is what they are told of who asks.
    ///
    /// # Errors
    ///
    /// When the settings leave nothing to ask, or no proxy to ask through.
    pub fn new(settings: &LeakSettings, agent: String) -> Result<Self, NotSetUp> {
        let gaps = (SUBTITLES_GAP, RELEASES_GAP);
        Self::at(((SUBTITLES, RELEASES), gaps), settings, agent)
    }

    /// The same at other addresses, with these pauses between two requests.
    ///
    /// # Errors
    ///
    /// As [`Leaks::new`].
    pub fn at(
        ((subtitles, releases), (subtitles_gap, releases_gap)): (
            (&str, &str),
            (Duration, Duration),
        ),
        settings: &LeakSettings,
        agent: String,
    ) -> Result<Self, NotSetUp> {
        if settings.proxy_url.is_empty() {
            return Err(NotSetUp::NoProxy);
        }
        let client = Client::through(settings.proxy_url.expose(), WAIT)?;
        let has_key = !settings.opensubtitles_api_key.is_empty();
        if !has_key && !settings.xrel_enabled {
            return Err(NotSetUp::NoSource);
        }
        let service = |name, base, gap| Service::new(client.clone(), (name, base), gap);
        Ok(Self {
            subtitles: has_key.then(|| service("OpenSubtitles", subtitles, subtitles_gap)),
            releases: settings
                .xrel_enabled
                .then(|| service("xREL", releases, releases_gap)),
            key: settings.opensubtitles_api_key.clone(),
            agent,
        })
    }

    /// Whether everybody is to be left alone for now.
    #[must_use]
    pub fn are_resting(&self) -> bool {
        let mut services = self.subtitles.iter().chain(&self.releases);
        services.all(Service::is_resting)
    }

    /// Asks everybody about some episodes of a season. Who doesn't answer has no sign.
    pub async fn signs(&self, wanted: Wanted<'_>) -> Found {
        let (subtitles, releases) = tokio::join!(self.uploads(wanted), self.listings(wanted));
        let is_whole = subtitles.is_some() && releases.is_some();
        let signs = subtitles.into_iter().chain(releases).flatten().collect();
        Found { signs, is_whole }
    }

    /// The uploads of subtitles: of the whole season at once if that fits in one answer, else of each
    /// episode, the oldest first. None when one isn't answered.
    async fn uploads(&self, wanted: Wanted<'_>) -> Option<Vec<(i32, Sign)>> {
        let Some(service) = &self.subtitles else {
            return Some(Vec::new());
        };
        if wanted.episodes.len() > 1 {
            let page = self.upload_page(service, wanted, None).await?;
            if page.is_all {
                return Some(page.signs);
            }
        }
        let mut signs = Vec::new();
        for episode in wanted.episodes {
            let page = self.upload_page(service, wanted, Some(*episode)).await?;
            signs.extend(page.signs);
        }
        Some(signs)
    }

    /// The parameters are in alphabetical order: it sends whoever has them otherwise elsewhere.
    async fn upload_page(
        &self,
        service: &Service,
        wanted: Wanted<'_>,
        episode: Option<i32>,
    ) -> Option<read::Page> {
        let series = read::imdb_number(wanted.imdb_id)?;
        let season = wanted.season.to_string();
        let number = episode.map(|episode| episode.to_string());
        let mut query = Vec::new();
        query.extend(number.as_deref().map(|number| ("episode_number", number)));
        query.extend([
            ("order_by", "upload_date"),
            ("order_direction", "asc"),
            ("parent_imdb_id", series),
            ("season_number", &season),
        ]);
        let headers = [
            ("api-key", self.key.expose()),
            ("user-agent", self.agent.as_str()),
        ];
        let answer = service.get("/subtitles", (&query, &headers)).await?;
        Some(read::uploads(&answer, (wanted.season, episode)))
    }

    /// The listed releases, in the same way.
    async fn listings(&self, wanted: Wanted<'_>) -> Option<Vec<(i32, Sign)>> {
        let Some(service) = &self.releases else {
            return Some(Vec::new());
        };
        let name = read::plain(wanted.title);
        let season = format!("{name} S{:02}", wanted.season);
        let page = self.listing_page(service, wanted, &season).await?;
        if page.is_all {
            return Some(page.signs);
        }
        let mut signs = page.signs;
        for episode in wanted.episodes {
            let asked = format!("{season}E{episode:02}");
            signs.extend(self.listing_page(service, wanted, &asked).await?.signs);
        }
        Some(signs)
    }

    async fn listing_page(
        &self,
        service: &Service,
        wanted: Wanted<'_>,
        text: &str,
    ) -> Option<read::Page> {
        let limit = MOST_RELEASES.to_string();
        let query = [("q", text), ("scene", "1"), ("p2p", "1"), ("limit", &limit)];
        let headers = [("user-agent", self.agent.as_str())];
        let path = "/search/releases.json";
        let answer = service.get(path, (&query, &headers)).await?;
        let of = (wanted.imdb_id, wanted.season);
        Some(read::releases(&answer, of, MOST_RELEASES))
    }
}

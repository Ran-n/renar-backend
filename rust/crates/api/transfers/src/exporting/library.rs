/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.486219
+ Revised: 	2026/12/25 19:45:11.959289
*/

//! The library in an export: every entry with its title, its watches, grades and pictures. It is
//! read and written a part at a time, each in as many questions however many entries it has.

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use renar_api_shared::ApiError;
use renar_platform_database::Work;
use renar_platform_database::library::Still;
use renar_platform_database::transfers::{
    ExportedAuthor, ExportedEntry, ExportedStatus, ExportedWatch, NamedPicture, OfEntry,
};
use serde::Serialize;

use super::account::TitleOut;
use super::build::Uploaded;
use super::write::{List, iso, some_iso};

/// How many entries are in memory at once.
const PART: i64 = 100;

#[derive(Serialize)]
struct AuthorOut {
    source: &'static str,
    #[serde(rename = "ref")]
    id: Option<String>,
    name: String,
}

#[derive(Serialize)]
struct EditionOut {
    source: &'static str,
    #[serde(rename = "ref")]
    id: String,
    isbn_13: Option<String>,
}

/// Where something was watched.
#[derive(Serialize)]
struct PlaceOut {
    screen: Option<String>,
    provider_id: Option<i32>,
    provider_name: Option<String>,
}

#[derive(Serialize)]
struct WatchOut {
    season: Option<i32>,
    episode: Option<i32>,
    rating: Option<i32>,
    #[serde(serialize_with = "iso")]
    watched_at: DateTime<Utc>,
    /// Only an event says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    is_first_watch: Option<bool>,
    utc_offset_minutes: Option<i32>,
    date_origin: Option<String>,
    #[serde(flatten)]
    place: PlaceOut,
}

impl WatchOut {
    fn episode(watch: ExportedWatch) -> Self {
        Self {
            season: watch.season,
            episode: watch.episode,
            rating: watch.rating,
            watched_at: watch.watched_at,
            is_first_watch: None,
            utc_offset_minutes: watch.utc_offset_minutes,
            date_origin: watch.date_origin,
            place: PlaceOut {
                screen: watch.screen,
                provider_id: watch.provider_id,
                provider_name: watch.provider_name,
            },
        }
    }

    fn event(watch: ExportedWatch) -> Self {
        let is_first = watch.is_first;
        Self {
            is_first_watch: Some(is_first),
            ..Self::episode(watch)
        }
    }
}

#[derive(Serialize)]
struct SeasonOut {
    season: i32,
    rating: i32,
}

#[derive(Serialize)]
struct StatusOut {
    status: String,
    #[serde(serialize_with = "some_iso")]
    changed_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
struct StillOut {
    season: i32,
    episode: i32,
    image: Option<String>,
}

#[derive(Serialize)]
struct EntryOut {
    #[serde(flatten)]
    title: TitleOut,
    original_title: Option<String>,
    status: String,
    rating: Option<i32>,
    notes: Option<String>,
    url: Option<String>,
    is_favorite: bool,
    current_season: Option<i32>,
    current_episode: Option<i32>,
    episodes_watched: i32,
    page_count: Option<i32>,
    authors: Vec<AuthorOut>,
    pages_read: i32,
    edition_pages: Option<i32>,
    edition: Option<EditionOut>,
    edition_source: Option<String>,
    poster: Option<String>,
    backdrop: Option<String>,
    #[serde(serialize_with = "iso")]
    added_at: DateTime<Utc>,
    #[serde(serialize_with = "iso")]
    updated_at: DateTime<Utc>,
    #[serde(serialize_with = "some_iso")]
    last_watched_at: Option<DateTime<Utc>>,
    episode_watches: Vec<WatchOut>,
    watch_events: Vec<WatchOut>,
    season_ratings: Vec<SeasonOut>,
    status_history: Vec<StatusOut>,
    episode_stills: Vec<StillOut>,
}

/// Things by the entry they belong to, each entry's in their order.
struct ByEntry<T>(HashMap<i32, Vec<T>>);

impl<T> ByEntry<T> {
    fn of(things: impl IntoIterator<Item = (i32, T)>) -> Self {
        let mut by_entry: HashMap<i32, Vec<T>> = HashMap::new();
        for (entry, thing) in things {
            by_entry.entry(entry).or_default().push(thing);
        }
        Self(by_entry)
    }

    fn whole(things: Vec<OfEntry<T>>) -> Self {
        Self::of(things.into_iter().map(|one| (one.entry_id, one.what)))
    }

    fn take<U>(&mut self, entry: i32, made: impl FnMut(T) -> U) -> Vec<U> {
        let things = self.0.remove(&entry).unwrap_or_default();
        things.into_iter().map(made).collect()
    }
}

/// Everything that belongs to some entries.
struct Belongings {
    episodes: ByEntry<ExportedWatch>,
    events: ByEntry<ExportedWatch>,
    seasons: ByEntry<SeasonOut>,
    statuses: ByEntry<ExportedStatus>,
    stills: ByEntry<Still>,
    /// By title.
    authors: HashMap<i32, Vec<ExportedAuthor>>,
}

impl Belongings {
    async fn of(work: &mut Work, entries: &[ExportedEntry]) -> Result<Self, ApiError> {
        let ids: Vec<i32> = entries.iter().map(|entry| entry.id).collect();
        let titles: Vec<i32> = entries.iter().map(|entry| entry.title_id).collect();
        let seasons = work.exported_season_ratings(&ids).await?.into_iter();
        let seasons = seasons.map(|(entry, season, rating)| (entry, SeasonOut { season, rating }));
        Ok(Self {
            episodes: ByEntry::whole(work.exported_episodes(&ids).await?),
            events: ByEntry::whole(work.exported_events(&ids).await?),
            seasons: ByEntry::of(seasons),
            statuses: ByEntry::whole(work.exported_statuses(&ids).await?),
            stills: ByEntry::whole(work.exported_stills(&ids).await?),
            authors: ByEntry::whole(work.exported_authors(&titles).await?).0,
        })
    }

    fn entry(&mut self, entry: ExportedEntry, uploaded: &mut Uploaded) -> EntryOut {
        let (poster, backdrop) = (entry.poster(), entry.backdrop());
        let authors = self.authors.remove(&entry.title_id).unwrap_or_default();
        EntryOut {
            title: entry.title.into(),
            original_title: entry.original_title,
            status: entry.status,
            rating: entry.rating,
            notes: entry.notes,
            url: entry.url,
            is_favorite: entry.is_favorite,
            current_season: entry.current_season,
            current_episode: entry.current_episode,
            episodes_watched: entry.episodes_watched,
            page_count: entry.page_count,
            authors: authors.into_iter().map(author_out).collect(),
            pages_read: entry.pages_read,
            edition_pages: entry.edition_pages,
            edition: edition_out(entry.edition, entry.edition_isbn),
            edition_source: entry.edition_source,
            poster: uploaded.name(poster),
            backdrop: uploaded.name(backdrop),
            added_at: entry.created_at,
            updated_at: entry.updated_at,
            last_watched_at: entry.last_watched_at,
            episode_watches: self.episodes.take(entry.id, WatchOut::episode),
            watch_events: self.events.take(entry.id, WatchOut::event),
            season_ratings: self.seasons.take(entry.id, |season| season),
            status_history: self.statuses.take(entry.id, status_out),
            episode_stills: self
                .stills
                .take(entry.id, |still| still_out(still, uploaded)),
        }
    }
}

fn author_out(author: ExportedAuthor) -> AuthorOut {
    AuthorOut {
        source: "authors",
        id: author.author_id,
        name: author.name,
    }
}

fn status_out(past: ExportedStatus) -> StatusOut {
    StatusOut {
        status: past.status,
        changed_at: past.changed_at,
    }
}

fn edition_out(id: Option<String>, isbn_13: Option<String>) -> Option<EditionOut> {
    Some(EditionOut {
        source: "editions",
        id: id?,
        isbn_13,
    })
}

fn still_out(still: Still, uploaded: &mut Uploaded) -> StillOut {
    let picture = NamedPicture {
        hash: still.hash,
        source: still.source,
    };
    StillOut {
        season: still.season,
        episode: still.episode,
        image: uploaded.name(Some(picture)),
    }
}

/// Writes the library, and notes the pictures that were uploaded for it.
pub async fn write(
    work: &mut Work,
    (user, to): (i32, &Path),
    pictures: &mut Uploaded,
) -> Result<(), ApiError> {
    let mut list = List::new(to)?;
    let mut after = 0;
    loop {
        let entries = work.exported_entries(user, (after, PART)).await?;
        let Some(newest) = entries.last() else {
            return list.end();
        };
        after = newest.id;
        let mut belongings = Belongings::of(work, &entries).await?;
        let rows: Vec<EntryOut> = entries
            .into_iter()
            .map(|entry| belongings.entry(entry, pictures))
            .collect();
        list.add(&rows)?;
    }
}

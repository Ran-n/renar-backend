/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.574179
+ Revised: 	2026/12/26 19:24:45.244856
*/

//! An entry of someone's library, as every answer has it.

mod pictured;

use chrono::{DateTime, NaiveDate, Utc};
use renar_api_shared::{moment, some_moment};
use renar_model_library::{EpisodeCounts, Position, percent};
use renar_platform_database::{Entry, EntrySheet};
use serde::Serialize;

use crate::EditionOut;
use pictured::{IsPremium, Pictured, pictured};

/// An author of a book.
#[derive(Debug, Clone, Serialize)]
struct AuthorOut {
    id: i32,
    name: String,
}

/// See the module. The order of its parts and their fields is part of the contract.
#[derive(Debug, Clone, Serialize)]
pub struct EntryOut {
    #[serde(flatten)]
    pictured: Pictured,
    #[serde(flatten)]
    about: About,
    #[serde(flatten)]
    place: Place,
    #[serde(flatten)]
    book: BookPlace,
    is_favorite: bool,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "moment")]
    updated_at: DateTime<Utc>,
    #[serde(serialize_with = "some_moment")]
    last_watched_at: Option<DateTime<Utc>>,
}

/// What is known of its title.
#[derive(Debug, Clone, Serialize)]
struct About {
    title_id: i32,
    runtime_minutes: Option<i32>,
    total_episodes: Option<i32>,
    total_seasons: Option<i32>,
    genres: Vec<String>,
    overview: Option<String>,
    tagline: Option<String>,
    show_status: Option<String>,
    release_date: Option<NaiveDate>,
}

/// Where its owner is with it.
#[derive(Debug, Clone, Serialize)]
struct Place {
    url: Option<String>,
    status: &'static str,
    rating: Option<i32>,
    notes: Option<String>,
    current_season: Option<i32>,
    current_episode: Option<i32>,
    current_episode_name: Option<String>,
    current_season_total_episodes: Option<usize>,
    next_season: Option<i32>,
    next_episode: Option<i32>,
    next_episode_name: Option<String>,
    next_season_total_episodes: Option<usize>,
    episodes_watched: i32,
    episodes_aired: Option<i32>,
    episodes_left: Option<i32>,
}

/// Where they are in a book.
#[derive(Debug, Clone, Serialize)]
struct BookPlace {
    page_count: Option<i32>,
    authors: Vec<AuthorOut>,
    pages_read: i32,
    edition_pages: Option<i32>,
    pages_total: Option<i32>,
    progress_percent: Option<i64>,
    edition: Option<EditionOut>,
    edition_source: Option<String>,
}

/// The pages of an owner's copy: as they say, else as its edition says, else the book's.
#[must_use]
pub fn pages_total((own, edition, book): (Option<i32>, Option<i32>, Option<i32>)) -> Option<i32> {
    own.or(edition.filter(|pages| *pages != 0)).or(book)
}

fn about(entry: &Entry, genres: Vec<String>) -> About {
    let title = &entry.title;
    About {
        title_id: title.id,
        runtime_minutes: title.runtime_minutes,
        total_episodes: title.total_episodes,
        total_seasons: title.total_seasons,
        genres,
        overview: title.overview.clone(),
        tagline: title.tagline.clone(),
        show_status: title.show_status.clone(),
        release_date: title.release_date,
    }
}

fn place(entry: &Entry, position: &Position<'_>, counts: EpisodeCounts) -> Place {
    let next = position.next;
    Place {
        url: entry.url.clone(),
        status: entry.status.name(),
        rating: entry.rating,
        notes: entry.notes.clone(),
        current_season: entry.current_season,
        current_episode: entry.current_episode,
        current_episode_name: position.current.and_then(|one| one.name.clone()),
        current_season_total_episodes: position.current_total,
        next_season: next.map(|next| next.season),
        next_episode: next.map(|next| next.number),
        next_episode_name: next.and_then(|next| next.name.clone()),
        next_season_total_episodes: position.next_total,
        episodes_watched: entry.episodes_watched,
        episodes_aired: counts.aired,
        episodes_left: counts.left,
    }
}

impl EntryOut {
    /// An entry as its owner sees it. Their own pictures show while they are premium until
    /// `premium_until`.
    #[must_use]
    pub fn of(sheet: EntrySheet, premium_until: Option<DateTime<Utc>>) -> Self {
        let is_premium = IsPremium(premium_until.is_some_and(|until| until > Utc::now()));
        let entry = &sheet.entry;
        let at = (entry.current_season, entry.current_episode);
        let position = Position::among(&sheet.episodes, at, Utc::now().date_naive());
        let edition_pages = sheet
            .edition
            .as_ref()
            .and_then(|edition| edition.page_count);
        let total = pages_total((entry.edition_pages, edition_pages, entry.title.page_count));
        let author = |(id, name)| AuthorOut { id, name };
        Self {
            pictured: pictured(entry, is_premium),
            about: about(entry, sheet.genres),
            place: place(entry, &position, sheet.counts),
            book: BookPlace {
                page_count: entry.title.page_count,
                authors: sheet.authors.into_iter().map(author).collect(),
                pages_read: entry.pages_read,
                edition_pages: entry.edition_pages,
                pages_total: total,
                progress_percent: percent(entry.pages_read, total),
                // A guess that found no edition isn't told.
                edition_source: entry
                    .edition_source
                    .clone()
                    .filter(|_| sheet.edition.is_some()),
                edition: sheet.edition.map(EditionOut::from),
            },
            is_favorite: entry.is_favorite,
            created_at: entry.created_at,
            updated_at: entry.updated_at,
            last_watched_at: entry.last_watched_at,
        }
    }

    /// The same with the name its title has in the reader's language.
    #[must_use]
    pub fn named(mut self, name: Option<String>) -> Self {
        if let Some(name) = name {
            self.pictured.display_title = name;
        }
        self
    }

    /// The same as anyone but its owner may see it: without their notes, their link and when they
    /// last watched it.
    #[must_use]
    pub fn for_others(mut self) -> Self {
        self.place.notes = None;
        self.place.url = None;
        self.last_watched_at = None;
        self
    }
}

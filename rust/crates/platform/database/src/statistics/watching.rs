/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.260196
+ Revised: 	2026/12/27 18:04:53.008796
*/

//! What the statistics page reads of one account: its entries, watches and place in the ranking.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An entry, with what the statistics need of its title.
#[derive(Debug, Clone, Default, PartialEq, Eq, FromRow)]
pub struct Counted {
    /// Its number.
    pub id: i32,
    /// The number of its title.
    pub title_id: i32,
    /// `film`, `tv_show` or `book`.
    pub kind: String,
    /// Where its owner is with it.
    pub status: String,
    /// What they gave it.
    pub rating: Option<i32>,
    /// Whether it is a favourite.
    pub is_favorite: bool,
    /// Episodes seen.
    pub episodes_watched: i32,
    /// Pages read.
    pub pages_read: i32,
    /// The pages of its owner's copy.
    pub pages_total: Option<i32>,
    /// Minutes of a film or of an episode.
    pub runtime_minutes: Option<i32>,
    /// Episodes of the series.
    pub total_episodes: Option<i32>,
    /// The title's name.
    pub title: String,
    /// Whether the title has a poster.
    pub has_poster: bool,
    /// The hash of the picture its owner put in the poster's place.
    pub own_poster: Option<String>,
    /// The genres, by name.
    pub genres: Vec<String>,
}

/// One time something was watched or finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Watched {
    /// When.
    pub at: DateTime<Utc>,
    /// The minutes the watcher's clock was ahead of UTC, if known.
    pub offset: Option<i16>,
    /// Whether the date is a guess: a bulk mark, or an import without one.
    pub is_guess: bool,
}

/// An account's place among those that count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Place {
    /// Its minutes of watching.
    pub value: i64,
    /// How many confirmed, unbanned accounts are before it.
    pub ahead: i64,
    /// How many such accounts there are.
    pub total: i32,
}

const ENTRIES: &str = "SELECT media_items.id, titles.id AS title_id,
        titles.media_type::text AS kind, media_items.status::text AS status, rating, is_favorite,
        episodes_watched, pages_read,
        coalesce(edition_pages, nullif(editions.page_count, 0), titles.page_count) AS pages_total,
        titles.runtime_minutes, titles.total_episodes, titles.title,
        coalesce(titles.poster_url, '') <> '' AS has_poster, images.hash AS own_poster,
        ARRAY(SELECT name::text FROM genres JOIN title_genres ON genre_id = genres.id
            WHERE title_genres.title_id = titles.id ORDER BY name) AS genres
    FROM media_items JOIN titles ON titles.id = media_items.title_id
        LEFT JOIN editions ON editions.id = media_items.edition_id
        LEFT JOIN images ON images.id = custom_poster_image_id
    WHERE user_id = $1 ORDER BY media_items.id";

const EPISODES_SEEN: &str = "SELECT watched_at AS at, utc_offset_minutes AS offset,
        coalesce(date_origin IN ('bulk', 'assumed'), false) AS is_guess
    FROM episode_watches JOIN media_items ON media_items.id = media_item_id
    WHERE user_id = $1 ORDER BY episode_watches.id";

/// A whole-item watch is written when a book or film is started and moved to the finish, so the
/// first one of an entry still in progress is a start.
const FINISHES: &str = "SELECT watched_at AS at, utc_offset_minutes AS offset,
        coalesce(date_origin IN ('bulk', 'assumed'), false) AS is_guess
    FROM watch_events JOIN media_items ON media_items.id = media_item_id
        JOIN titles ON titles.id = media_items.title_id
    WHERE user_id = $1 AND titles.media_type IN ('film', 'book')
        AND season IS NULL AND episode IS NULL
        AND (media_items.status = 'completed' OR is_initial IS NOT TRUE)
    ORDER BY watch_events.id";

const REREADS: &str = "SELECT media_item_id, count(*) FROM watch_events
    JOIN media_items ON media_items.id = media_item_id
    JOIN titles ON titles.id = media_items.title_id
    WHERE user_id = $1 AND titles.media_type = 'book' AND season IS NULL AND episode IS NULL
        AND is_initial IS NOT TRUE
    GROUP BY media_item_id";

/// What each watched episode of known length adds to, or takes from, the show's usual length.
const CORRECTIONS: &str = "SELECT media_item_id,
        sum(episodes.runtime_minutes - coalesce(titles.runtime_minutes, $2))::bigint
    FROM episode_watches JOIN media_items ON media_items.id = media_item_id
        JOIN titles ON titles.id = media_items.title_id
        JOIN episodes ON episodes.title_id = titles.id
            AND episodes.season = episode_watches.season AND episode_number = episode
    WHERE user_id = $1 AND episodes.runtime_minutes IS NOT NULL
    GROUP BY media_item_id";

/// `ix_users_ranking` alone answers the count: it holds the accounts that count, and its scan starts at
/// the first of those with the same minutes.
const PLACE: &str = "SELECT mine.total_watch_minutes AS value,
        (SELECT count(*) FROM users WHERE email_confirmed AND NOT banned
            AND total_watch_minutes >= mine.total_watch_minutes
            AND (total_watch_minutes > mine.total_watch_minutes
                OR created_at < mine.created_at)) AS ahead,
        coalesce((SELECT total_users FROM app_counters WHERE id = 1), 0) AS total
    FROM users mine WHERE mine.id = $1";

impl Work {
    /// Every entry of an account, oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn counted_entries(&mut self, user: i32) -> Result<Vec<Counted>> {
        let list = sqlx::query_as(ENTRIES).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Every episode an account watched.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn episodes_seen(&mut self, user: i32) -> Result<Vec<Watched>> {
        let list = sqlx::query_as(EPISODES_SEEN).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Every time an account finished a book or a film.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn finishes(&mut self, user: i32) -> Result<Vec<Watched>> {
        let list = sqlx::query_as(FINISHES).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// How many times each book was read again, by entry.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn rereads(&mut self, user: i32) -> Result<HashMap<i32, i64>> {
        let list = sqlx::query_as(REREADS).bind(user);
        let rows: Vec<(i32, i64)> = list.fetch_all(&mut *self.0).await?;
        Ok(rows.into_iter().collect())
    }

    /// The minutes to add to each show's usual count, by entry: an episode counts its own length.
    /// `usual` is the length of an episode of a show that names none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn runtime_corrections(
        &mut self,
        user: i32,
        usual: i32,
    ) -> Result<HashMap<i32, i64>> {
        let list = sqlx::query_as(CORRECTIONS).bind(user).bind(usual);
        let rows: Vec<(i32, i64)> = list.fetch_all(&mut *self.0).await?;
        Ok(rows.into_iter().collect())
    }

    /// Where an account stands by the time it watched; of two with the same time, the older
    /// account is first.
    ///
    /// # Errors
    ///
    /// When the database fails, or there is no such account.
    pub async fn ranking_place(&mut self, user: i32) -> Result<Place> {
        let place = sqlx::query_as(PLACE).bind(user);
        Ok(place.fetch_one(&mut *self.0).await?)
    }
}

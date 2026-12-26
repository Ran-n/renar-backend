/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:56.098183
+ Revised: 	2026/12/26 21:14:43.367318
*/

//! What is still to come of the titles someone follows, and what already came.

use chrono::NaiveDate;
use renar_model_titles::Kind;
use sqlx::FromRow;

use super::Entry;
use super::entry::select_entries;
use crate::{Result, Work};

/// The filters of what is upcoming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Followed {
    /// Whose entries.
    pub user: i32,
    /// Only with this status, by its name.
    pub status: Option<&'static str>,
    /// Only this kind of title.
    pub kind: Option<Kind>,
}

/// A show's next episode, or a film's release, still to come.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Coming {
    /// The entry that follows it.
    pub entry_id: i32,
    /// The day.
    pub day: NaiveDate,
    /// The season of the episode.
    pub season: Option<i32>,
    /// Its number.
    pub episode: Option<i32>,
    /// Its name.
    pub name: Option<String>,
}

/// An episode that aired.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Aired {
    /// The series.
    pub title_id: i32,
    /// The day.
    pub air_date: NaiveDate,
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub episode_number: i32,
    /// Its name.
    pub name: Option<String>,
}

impl Work {
    /// A page of what airs or opens today or later, the soonest first: every show that wasn't
    /// dropped, and the films still wanted.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn coming(
        &mut self,
        (followed, today): (Followed, NaiveDate),
        (limit, offset): (i64, i64),
    ) -> Result<Vec<Coming>> {
        let page = "SELECT media_items.id AS entry_id,
                CASE WHEN titles.media_type = 'tv_show' THEN next_episode_air_date
                    ELSE release_date END AS day,
                CASE WHEN titles.media_type = 'tv_show' THEN next_episode_season END AS season,
                CASE WHEN titles.media_type = 'tv_show' THEN next_episode_number END AS episode,
                CASE WHEN titles.media_type = 'tv_show' THEN next_episode_name END AS name
            FROM media_items JOIN titles ON titles.id = title_id
            WHERE user_id = $1 AND tmdb_id IS NOT NULL
                AND CASE WHEN titles.media_type = 'tv_show' THEN next_episode_air_date
                    ELSE release_date END >= $4
                AND ((titles.media_type = 'tv_show' AND status <> 'dropped')
                    OR (titles.media_type = 'film' AND status = 'want_to_watch'))
                AND ($2::text IS NULL OR status = $2::watchstatus)
                AND ($3::text IS NULL OR titles.media_type = $3::mediatype)
            ORDER BY day, titles.id LIMIT $5 OFFSET $6";
        let page = sqlx::query_as(page)
            .bind(followed.user)
            .bind(followed.status)
            .bind(followed.kind.map(Kind::stored))
            .bind(today)
            .bind(limit)
            .bind(offset);
        Ok(page.fetch_all(&mut *self.0).await?)
    }

    /// Someone's entries of series that weren't dropped and that the film catalogue knows, only
    /// with a status if one is asked for.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn followed_series(&mut self, followed: Followed) -> Result<Vec<Entry>> {
        let list = concat!(
            select_entries!(),
            "WHERE media_items.user_id = $1 AND titles.media_type = 'tv_show'
                AND titles.tmdb_id IS NOT NULL AND media_items.status <> 'dropped'
                AND ($2::text IS NULL OR media_items.status = $2::watchstatus)"
        );
        let list = sqlx::query_as(list)
            .bind(followed.user)
            .bind(followed.status);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The episodes of these series that aired before a day, the last `limit` of each. Those of
    /// one day all come along, in the order of their numbers.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn aired_before(
        &mut self,
        titles: &[i32],
        (before, limit): (NaiveDate, i64),
    ) -> Result<Vec<Aired>> {
        let list = "SELECT title_id, air_date, season, episode_number, name FROM (
                SELECT title_id, air_date, season, episode_number, name,
                    rank() OVER (PARTITION BY title_id ORDER BY air_date DESC) AS rank
                FROM episodes WHERE title_id = ANY($1) AND air_date < $2) AS ranked
            WHERE rank <= $3 ORDER BY air_date DESC, title_id, season, episode_number";
        let list = sqlx::query_as(list).bind(titles).bind(before).bind(limit);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Someone's entries of films that came out before a day: the newest `limit`, with every one
    /// of the last day, always in the same order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn released_films(
        &mut self,
        followed: Followed,
        (before, limit): (NaiveDate, i64),
    ) -> Result<Vec<Entry>> {
        let list = concat!(
            select_entries!(),
            "WHERE media_items.id IN (SELECT id FROM (
                SELECT mine.id, rank() OVER (ORDER BY film.release_date DESC) AS rank
                FROM media_items AS mine JOIN titles AS film ON film.id = mine.title_id
                WHERE mine.user_id = $1 AND film.media_type = 'film' AND film.tmdb_id IS NOT NULL
                    AND mine.status <> 'dropped' AND film.release_date < $3
                    AND ($2::text IS NULL OR mine.status = $2::watchstatus)) AS ranked
                WHERE rank <= $4)
            ORDER BY titles.release_date DESC, media_items.id"
        );
        let list = sqlx::query_as(list)
            .bind(followed.user)
            .bind(followed.status)
            .bind(before)
            .bind(limit);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

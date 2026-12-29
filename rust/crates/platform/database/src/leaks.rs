/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:13:38.115072
+ Revised: 	2026/12/29 23:41:40.015480
*/

//! The episodes that got out before their air date: which are looked for, those that wait for an
//! admin, and opening and refusing them. What an open one makes of a library is in `library/out.rs`.
//!
//! Of what somebody else published only the moment of the first sign is kept, never who or what.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::library::{has_leaked, has_only_hidden, hidden_marks, official_day, shows_leaks};
use crate::{Preferences, Result, Work};

/// An episode, by its series and numbers: its row may go and come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EpisodeKey {
    /// The title.
    pub title_id: i32,
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
}

/// An episode still to air that somebody who shows leaks follows.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Awaited {
    /// Its series.
    pub title_id: i32,
    /// The name of that.
    pub title: String,
    /// Its number at `IMDb`, which every source goes by.
    pub imdb_id: String,
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// The day it airs.
    pub air_date: NaiveDate,
}

/// A leak, as the panel lists it.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ListedLeak {
    /// Its series.
    pub title_id: i32,
    /// The name of that.
    pub title: String,
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// The day it airs, if that is known.
    pub air_date: Option<NaiveDate>,
    /// When the first sign of it was.
    pub first_seen_at: DateTime<Utc>,
    /// When it was opened. None while it waits.
    pub opened_at: Option<DateTime<Utc>>,
    /// The admin who opened it. None when the server did, or a command.
    pub decided_by: Option<String>,
}

/// A series that an admin named.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct NamedSeries {
    /// Its number.
    pub id: i32,
    /// Its name.
    pub title: String,
    /// The year it began.
    pub year: Option<i32>,
}

/// Who decides on a leak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decider {
    /// The server by itself, which never overrules an operator.
    Server,
    /// An admin of the panel, or the operator with a command, who has no account here.
    Operator(Option<i32>),
}

impl Decider {
    const fn account(self) -> Option<i32> {
        match self {
            Self::Server => None,
            Self::Operator(id) => id,
        }
    }
}

/// The most rows of each kind on the page.
const LISTED: i64 = 200;

const AWAITED: &str =
    "SELECT titles.id AS title_id, title, imdb_id, season, episode_number AS number, air_date
    FROM titles JOIN episodes ON episodes.title_id = titles.id
    WHERE titles.id IN (SELECT title_id FROM users JOIN media_items ON user_id = users.id
            WHERE shows_leaks AND status <> 'dropped')
        AND media_type = 'tv_show' AND imdb_id <> '' AND season > 0
        AND air_date > $1 AND air_date <= $2
        AND NOT EXISTS (SELECT FROM episode_leaks AS known WHERE known.title_id = titles.id
            AND known.season = episodes.season AND known.episode_number = episodes.episode_number
            AND (opened_at IS NOT NULL OR refused_at IS NOT NULL))
    ORDER BY titles.id, season, episode_number";

impl Work {
    /// The episodes to look for: those of the series that somebody who shows leaks follows, which air
    /// after a day and up to another, and of which nothing was decided yet.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn awaited_episodes(
        &mut self,
        (after, until): (NaiveDate, NaiveDate),
    ) -> Result<Vec<Awaited>> {
        let list = sqlx::query_as(AWAITED).bind(after).bind(until);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Notes that an episode seems to have got out, for an admin to decide, with the moment of its first
    /// sign. Whether that is news.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn suspect_leak(
        &mut self,
        episode: EpisodeKey,
        first_seen: DateTime<Utc>,
    ) -> Result<bool> {
        let note =
            "INSERT INTO episode_leaks AS known (title_id, season, episode_number, first_seen_at)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (title_id, season, episode_number) DO UPDATE
                SET first_seen_at = excluded.first_seen_at
                WHERE known.first_seen_at > excluded.first_seen_at
            RETURNING xmax = 0";
        let note = sqlx::query_scalar(note).bind(episode.title_id);
        let note = note.bind(episode.season).bind(episode.number);
        let is_new: Option<bool> = note.bind(first_seen).fetch_optional(&mut *self.0).await?;
        Ok(is_new == Some(true))
    }

    /// Opens a leak: from now on the episode counts as out for whoever shows leaks. Whether it did.
    /// What was refused stays so when it is the server that decides. One that is opened again is open from
    /// now, not from the first time.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn open_leak(
        &mut self,
        episode: EpisodeKey,
        (first_seen, by): (Option<DateTime<Utc>>, Decider),
    ) -> Result<bool> {
        let open = "INSERT INTO episode_leaks AS known
                (title_id, season, episode_number, first_seen_at, opened_at, decided_by)
            VALUES ($1, $2, $3, coalesce($4, now()), now(), $5)
            ON CONFLICT (title_id, season, episode_number) DO UPDATE
                SET first_seen_at = least(known.first_seen_at, excluded.first_seen_at),
                    opened_at = excluded.opened_at, refused_at = NULL, decided_by = $5
                WHERE (known.opened_at IS NULL AND known.refused_at IS NULL)
                    OR (known.refused_at IS NOT NULL AND $6)";
        let open = sqlx::query(open).bind(episode.title_id);
        let open = open.bind(episode.season).bind(episode.number);
        let open = open.bind(first_seen).bind(by.account());
        let open = open.bind(by != Decider::Server);
        let is_new = open.execute(&mut *self.0).await?.rows_affected() > 0;
        if is_new {
            self.settle_leak(episode.title_id).await?;
        }
        Ok(is_new)
    }

    /// Refuses a leak that waits, or closes an open one: what was watched stays, and the badges it gave go
    /// once their owners' are worked out again. Whether there was such a one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn refuse_leak(&mut self, episode: EpisodeKey, by: Decider) -> Result<bool> {
        let refuse = "UPDATE episode_leaks SET refused_at = now(), decided_by = $4
            WHERE title_id = $1 AND season = $2 AND episode_number = $3 AND refused_at IS NULL";
        let refuse = sqlx::query(refuse).bind(episode.title_id);
        let refuse = refuse.bind(episode.season).bind(episode.number);
        let refused = refuse.bind(by.account()).execute(&mut *self.0).await?;
        let is_new = refused.rows_affected() > 0;
        if is_new {
            self.settle_leak(episode.title_id).await?;
        }
        Ok(is_new)
    }

    /// Has the entries of an account looked at again whose series have a leak that hasn't aired, if it is
    /// about to choose otherwise about leaks ([`crate::Database::settle_account`]). Nobody else's: it is no news of
    /// the series. Call it before the choice is stored.
    pub(crate) async fn settle_choice(&mut self, user: i32, chosen: &Preferences) -> Result<()> {
        let other = "SELECT FROM users WHERE id = $1 AND shows_leaks <> $2 FOR NO KEY UPDATE";
        let other = sqlx::query(other).bind(user).bind(chosen.shows_leaks);
        if other.fetch_optional(&mut *self.0).await?.is_none() {
            return Ok(());
        }
        // The update waits for whoever is at the choice before this one and is about to delete the row.
        let note = "INSERT INTO unsettled_accounts (user_id) VALUES ($1)
            ON CONFLICT (user_id) DO UPDATE SET user_id = excluded.user_id";
        sqlx::query(note).bind(user).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Of which of these titles an account has seen nothing but what hasn't aired.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn only_seen_early(&mut self, user: i32, titles: &[i32]) -> Result<Vec<i32>> {
        let list = concat!(
            "SELECT title_id FROM media_items WHERE user_id = $1 AND title_id = ANY($2) AND ",
            has_only_hidden!()
        );
        let list = sqlx::query_scalar(list).bind(user).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Since when an account can have seen an episode of each of these titles that hasn't aired: since the first
    /// sign of a leak of one, or since it did. What it earned after that isn't told to others yet. Without
    /// the titles of which it can't have.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn first_early(
        &mut self,
        (user, titles): (i32, &[i32]),
    ) -> Result<Vec<(i32, DateTime<Utc>)>> {
        let list = concat!(
            "SELECT title_id, min(at) FROM (
                SELECT title_id, mark.watched_at AS at FROM media_items CROSS JOIN LATERAL
                    (SELECT mark.watched_at ",
            hidden_marks!(),
            ") AS mark WHERE user_id = $1 AND title_id = ANY($2)
                UNION ALL SELECT known.title_id, first_seen_at FROM episode_leaks AS known
                    LEFT JOIN episodes USING (title_id, season, episode_number)
                    WHERE known.title_id = ANY($2) AND (air_date <= ",
            official_day!(),
            ") IS NOT TRUE) AS early (title_id, at) GROUP BY title_id"
        );
        let list = sqlx::query_as(list).bind(user).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The leaks that wait, the ones to air first before the others, and then those that are open, the last
    /// opened first: at most 200 of each. One that aired is none any more.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn listed_leaks(&mut self) -> Result<Vec<ListedLeak>> {
        let list = "WITH known AS (
                SELECT * FROM episode_leaks LEFT JOIN episodes USING (title_id, season, episode_number)
                WHERE refused_at IS NULL AND (air_date <= (now() AT TIME ZONE 'UTC')::date) IS NOT TRUE
            ), chosen AS (
                (SELECT * FROM known WHERE opened_at IS NULL
                    ORDER BY air_date, title_id, season, episode_number LIMIT $1)
                UNION ALL (SELECT * FROM known WHERE opened_at IS NOT NULL
                    ORDER BY opened_at DESC, title_id, season, episode_number LIMIT $1))
            SELECT title_id, title, season, episode_number AS number, air_date, first_seen_at, opened_at,
                username AS decided_by
            FROM chosen JOIN titles ON titles.id = title_id LEFT JOIN users ON users.id = decided_by
            ORDER BY opened_at DESC NULLS FIRST, air_date, title_id, season, episode_number";
        let list = sqlx::query_as(list).bind(LISTED);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The series of this number, or else those of this name in any case, 20 at most: some are called like
    /// the number of another.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn series_named(&mut self, name: &str) -> Result<Vec<NamedSeries>> {
        if let Ok(id) = name.parse::<i32>() {
            let find =
                "SELECT id, title, year FROM titles WHERE media_type = 'tv_show' AND id = $1";
            let found = sqlx::query_as(find).bind(id);
            let found = found.fetch_all(&mut *self.0).await?;
            if !found.is_empty() {
                return Ok(found);
            }
        }
        let list = "SELECT id, title, year FROM titles WHERE media_type = 'tv_show'
                AND (lower(title) = lower($1) OR lower(original_title) = lower($1))
            ORDER BY id LIMIT 20";
        let list = sqlx::query_as(list).bind(name);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Whether an episode is listed, with the day it airs if that is known.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn day_of(&mut self, episode: EpisodeKey) -> Result<Option<Option<NaiveDate>>> {
        let find = "SELECT air_date FROM episodes
            WHERE title_id = $1 AND season = $2 AND episode_number = $3";
        let find = sqlx::query_scalar(find).bind(episode.title_id);
        let find = find.bind(episode.season).bind(episode.number);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The episodes of a season that are out for an account only because they leaked, by the day it is for
    /// them: their numbers, and when each was opened. None once they air.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn leaks_of_season(
        &mut self,
        (title, season): (i32, i32),
        (account, today): (i32, NaiveDate),
    ) -> Result<Vec<(i32, DateTime<Utc>)>> {
        let list = concat!(
            "SELECT episode_number, opened_at
            FROM episodes JOIN episode_leaks USING (title_id, season, episode_number)
            WHERE title_id = $1 AND season = $2 AND (air_date <= $4) IS NOT TRUE AND ",
            shows_leaks!("$3"),
            " AND ",
            has_leaked!("episodes", "now()")
        );
        let list = sqlx::query_as(list).bind(title).bind(season);
        let list = list.bind(account).bind(today);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

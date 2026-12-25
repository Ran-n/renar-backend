/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.759075
+ Revised: 	2026/12/25 18:30:31.759075
*/

//! The titles that the periodic tasks go through, and telling who follows a series of a new
//! episode. A scan takes minutes, so it reads only numbers here and each title when its turn
//! comes: people add and delete things meanwhile.

use chrono::Utc;
use renar_model_titles::Kind;
use sqlx::FromRow;

use crate::{Result, Work};

/// A film or series that someone has, and its number at the film catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Tracked {
    /// Its number.
    pub id: i32,
    /// What it is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its number at the film catalogue.
    pub number: i32,
}

/// Which titles a scan is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scan {
    /// Series that go on, and that someone hasn't dropped.
    Airing,
    /// Every series that someone hasn't dropped.
    Series,
    /// Films that someone wants to watch and that aren't out.
    Upcoming,
    /// Every film and series that someone has.
    Everything,
}

macro_rules! tracked {
    ($which:literal, $entry:literal) => {
        concat!(
            "SELECT id, media_type::text AS kind, tmdb_id AS number FROM titles
            WHERE tmdb_id IS NOT NULL AND ",
            $which,
            " AND EXISTS (SELECT FROM media_items WHERE title_id = titles.id AND ",
            $entry,
            ") ORDER BY id"
        )
    };
}

impl Scan {
    const fn query(self) -> &'static str {
        match self {
            Self::Airing => tracked!(
                "media_type = 'tv_show'
                AND (show_status IS NULL OR show_status NOT IN ('Ended', 'Canceled'))",
                "status <> 'dropped'"
            ),
            Self::Series => tracked!("media_type = 'tv_show'", "status <> 'dropped'"),
            Self::Upcoming => tracked!(
                "media_type = 'film'
                AND (release_date IS NULL OR release_date >= (now() AT TIME ZONE 'UTC')::date)",
                "status = 'want_to_watch'"
            ),
            Self::Everything => tracked!("media_type IN ('film', 'tv_show')", "true"),
        }
    }
}

/// An episode that was shown, and what its notification says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aired {
    /// Its season.
    pub season: i32,
    /// Its number in the season.
    pub number: i32,
    /// The notification's first line.
    pub title: String,
    /// The rest.
    pub body: String,
}

impl Work {
    /// The titles of a scan.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn tracked(&mut self, scan: Scan) -> Result<Vec<Tracked>> {
        Ok(sqlx::query_as(scan.query()).fetch_all(&mut *self.0).await?)
    }

    /// The films and series that nobody found at the film catalogue yet.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unmatched(&mut self) -> Result<Vec<i32>> {
        let list = "SELECT id FROM titles
            WHERE tmdb_id IS NULL AND media_type IN ('film', 'tv_show') ORDER BY id";
        Ok(sqlx::query_scalar(list).fetch_all(&mut *self.0).await?)
    }

    /// Takes the number at the film catalogue from a title, which counts as unmatched then.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn forget_number(&mut self, title: i32) -> Result<()> {
        let forget = "UPDATE titles SET tmdb_id = NULL, updated_at = $2 WHERE id = $1";
        let forget = sqlx::query(forget).bind(title).bind(Utc::now());
        forget.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Adds a notification of an episode for everyone who follows its series, unless they watched
    /// it or were told before. Whoever had finished the series goes on with it: once, so that
    /// finishing it again afterwards isn't overruled. Gives whom to tell once this is committed.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn announce(&mut self, title: i32, aired: &Aired) -> Result<Vec<i32>> {
        let waiting = "SELECT id FROM media_items WHERE title_id = $1 AND status <> 'dropped'
                AND NOT EXISTS (SELECT FROM episode_watches
                    WHERE media_item_id = media_items.id AND season = $2 AND episode = $3)
                AND NOT EXISTS (SELECT FROM notifications
                    WHERE media_item_id = media_items.id AND kind = 'new_episode'
                        AND season = $2 AND episode = $3)
            ORDER BY id FOR NO KEY UPDATE";
        let waiting = sqlx::query_scalar(waiting)
            .bind(title)
            .bind(aired.season)
            .bind(aired.number);
        let waiting: Vec<i32> = waiting.fetch_all(&mut *self.0).await?;
        if waiting.is_empty() {
            return Ok(Vec::new());
        }
        let resume = "UPDATE media_items SET status = 'watching', updated_at = $2
            WHERE id = ANY($1) AND status = 'completed'";
        let resume = sqlx::query(resume).bind(&waiting).bind(Utc::now());
        resume.execute(&mut *self.0).await?;
        let add = "INSERT INTO notifications (user_id, media_item_id, kind, title, body, season,
                episode, read, created_at)
            SELECT user_id, id, 'new_episode', $2, $3, $4, $5, false, $6
            FROM media_items WHERE id = ANY($1) ORDER BY id
            ON CONFLICT ON CONSTRAINT uq_notification_event DO NOTHING RETURNING user_id";
        let add = sqlx::query_scalar(add)
            .bind(&waiting)
            .bind(&aired.title)
            .bind(&aired.body)
            .bind(aired.season)
            .bind(aired.number)
            .bind(Utc::now());
        Ok(add.fetch_all(&mut *self.0).await?)
    }
}

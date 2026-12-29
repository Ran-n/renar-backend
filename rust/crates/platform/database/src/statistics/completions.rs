/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.702572
+ Revised: 	2026/12/29 15:35:00.045157
*/

//! How far the badges about a show can go, and up to which day somebody has all that it allows.
//!
//! The database counts the episodes itself, and how often they changed (triggers of
//! `0020_badge_ladder.sql`). What makes a badge complete is for its rules to say.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// The regular episodes of a title, those that aren't specials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct EpisodeCount {
    /// The title.
    pub title_id: i32,
    /// How many there are.
    pub regular: i32,
    /// How often one was added, changed or taken away.
    pub changes: i64,
}

/// A regular episode with a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct ShownEpisode {
    /// Its title.
    pub title_id: i32,
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// The day it is first shown.
    pub air_date: NaiveDate,
}

/// Up to when an account has all that a show allows for a badge.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Completion {
    /// The badge.
    #[sqlx(rename = "badge_code")]
    pub code: String,
    /// The show.
    pub title_id: i32,
    /// The [`EpisodeCount::changes`] it was worked out at. At another number it says nothing.
    pub episode_changes: i64,
    /// Complete on every day before this one.
    pub complete_until: NaiveDate,
}

const SAVE: &str = "INSERT INTO badge_completions AS kept
        (user_id, badge_code, title_id, episode_changes, complete_until)
    SELECT $1, * FROM unnest($2::text[], $3::int[], $4::bigint[], $5::date[])
    ON CONFLICT (user_id, badge_code, title_id) DO UPDATE
        SET episode_changes = excluded.episode_changes, complete_until = excluded.complete_until
        WHERE (kept.episode_changes, kept.complete_until)
            <> (excluded.episode_changes, excluded.complete_until)";

impl Work {
    /// How many regular episodes these titles have. One without any may be left out.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn regular_episodes(&mut self, titles: &[i32]) -> Result<Vec<EpisodeCount>> {
        let list = "SELECT title_id, regular, changes FROM title_episode_counts
            WHERE title_id = ANY($1)";
        let list = sqlx::query_as(list).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Those of these titles whose seasons aren't all stored yet. The newest may be missing for good:
    /// a catalogue counts it from the day it is announced. A borrowed list has seasons of its own.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn half_fetched(&mut self, titles: &[i32]) -> Result<Vec<i32>> {
        let list = "SELECT id FROM titles WHERE id = ANY($1)
            AND total_seasons - 1 > (SELECT count(DISTINCT season) FROM episodes
                WHERE title_id = titles.id AND season >= 1)
            AND NOT EXISTS (SELECT FROM borrowed_episodes WHERE title_id = titles.id)";
        let list = sqlx::query_scalar(list).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The regular episodes of these titles that have a day, in the order they are shown.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn shown_episodes_of(&mut self, titles: &[i32]) -> Result<Vec<ShownEpisode>> {
        let list = "SELECT title_id, season, episode_number AS number, air_date FROM episodes
            WHERE title_id = ANY($1) AND season >= 1 AND air_date IS NOT NULL
            ORDER BY title_id, air_date, season, episode_number";
        let list = sqlx::query_as(list).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// What was worked out of an account's badges about these titles.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn completions(&mut self, user: i32, titles: &[i32]) -> Result<Vec<Completion>> {
        let list = "SELECT badge_code, title_id, episode_changes, complete_until
            FROM badge_completions WHERE user_id = $1 AND title_id = ANY($2)";
        let list = sqlx::query_as(list).bind(user).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Keeps these in the place of what there was of some titles, or of all of them. Hold the
    /// account's row ([`Work::hold_badge_owner`]) first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_completions(
        &mut self,
        (user, titles): (i32, Option<&[i32]>),
        completions: &[Completion],
    ) -> Result<()> {
        let codes: Vec<&str> = completions.iter().map(|one| one.code.as_str()).collect();
        let about: Vec<i32> = completions.iter().map(|one| one.title_id).collect();
        let changes: Vec<i64> = completions.iter().map(|one| one.episode_changes).collect();
        let days: Vec<NaiveDate> = completions.iter().map(|one| one.complete_until).collect();
        let delete = "DELETE FROM badge_completions AS kept
            WHERE user_id = $1 AND ($2::int[] IS NULL OR title_id = ANY($2))
                AND NOT EXISTS (SELECT FROM unnest($3::text[], $4::int[]) AS given (code, title)
                    WHERE code = kept.badge_code AND title = kept.title_id)";
        let delete = sqlx::query(delete).bind(user).bind(titles);
        let delete = delete.bind(&codes).bind(&about);
        delete.execute(&mut *self.0).await?;
        if completions.is_empty() {
            return Ok(());
        }
        let save = sqlx::query(SAVE).bind(user).bind(&codes).bind(&about);
        let save = save.bind(&changes).bind(&days);
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Notes that these levels of an account, as code, title and tier, were complete.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_complete(
        &mut self,
        user: i32,
        (levels, now): (&[(&str, i32, i32)], DateTime<Utc>),
    ) -> Result<()> {
        let codes: Vec<&str> = levels.iter().map(|level| level.0).collect();
        let titles: Vec<i32> = levels.iter().map(|level| level.1).collect();
        let tiers: Vec<i32> = levels.iter().map(|level| level.2).collect();
        let note = "UPDATE user_badges SET completed_at = $5
            FROM unnest($2::text[], $3::int[], $4::int[]) AS given (code, title, level)
            WHERE user_id = $1 AND badge_code = code AND title_id = title AND tier = level
                AND completed_at IS NULL";
        let note = sqlx::query(note).bind(user).bind(codes).bind(titles);
        note.bind(tiers).bind(now).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Whether an account has one of these levels, as codes and the lowest tier of each that counts.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn has_level(&mut self, user: i32, levels: &[(&str, i32)]) -> Result<bool> {
        let (codes, tiers): (Vec<&str>, Vec<i32>) = levels.iter().copied().unzip();
        let find = "SELECT EXISTS (SELECT FROM user_badges
            JOIN unnest($2::text[], $3::int[]) AS given (code, level) ON badge_code = code
            WHERE user_id = $1 AND tier >= level)";
        let find = sqlx::query_scalar(find).bind(user).bind(codes).bind(tiers);
        Ok(find.fetch_one(&mut *self.0).await?)
    }
}

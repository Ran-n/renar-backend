/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:18.236326
+ Revised: 	2026/12/25 17:25:00.308599
*/

//! A shelf of badges: what is on it, what was shown and what goes first.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An earned tier on a shelf.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct OnShelf {
    /// Its number.
    pub id: i32,
    /// Which badge.
    pub code: String,
    /// Its tier.
    pub tier: i32,
    /// The title it is about.
    pub title_id: Option<i32>,
    /// That title's name.
    pub title: Option<String>,
    /// When it was reached.
    pub earned_at: DateTime<Utc>,
    /// Whether its card was shown, or it needs none.
    pub is_seen: bool,
    /// Its place among those shown first.
    pub showcase_position: Option<i32>,
}

const SHELF: &str = "SELECT user_badges.id, badge_code AS code, tier, title_id, titles.title,
        earned_at, seen_at IS NOT NULL AS is_seen, showcase_position
    FROM user_badges LEFT JOIN titles ON titles.id = title_id
    WHERE user_id = $1 AND badge_code = ANY($2)
    ORDER BY earned_at DESC, user_badges.id DESC";

const PLACE: &str = "UPDATE user_badges SET showcase_position = chosen.place
    FROM unnest($2::int[]) WITH ORDINALITY AS chosen (id, place)
    WHERE user_badges.id = chosen.id AND user_id = $1";

impl Work {
    /// The tiers an account earned of these badges, newest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn shelf(&mut self, user: i32, codes: &[&str]) -> Result<Vec<OnShelf>> {
        let list = sqlx::query_as(SHELF).bind(user).bind(codes);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Which of these badges are the account's.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn own_badges(&mut self, user: i32, ids: &[i32]) -> Result<Vec<i32>> {
        let list = "SELECT id FROM user_badges WHERE user_id = $1 AND id = ANY($2)";
        let list = sqlx::query_scalar(list).bind(user).bind(ids);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Writes down that these cards were shown, those not yet written down.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn see_badges(&mut self, ids: &[i32], now: DateTime<Utc>) -> Result<()> {
        let see = "UPDATE user_badges SET seen_at = $2 WHERE id = ANY($1) AND seen_at IS NULL";
        let see = sqlx::query(see).bind(ids).bind(now);
        see.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Shows these of an account's badges first, in this order. Hold the account's row
    /// ([`Work::hold_badge_owner`]) first: two saves at once would collide on a place.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_showcase(&mut self, user: i32, ids: &[i32]) -> Result<()> {
        // The places are free before they are given again: each is held by one badge.
        let free = "UPDATE user_badges SET showcase_position = NULL
            WHERE user_id = $1 AND showcase_position IS NOT NULL";
        sqlx::query(free).bind(user).execute(&mut *self.0).await?;
        let place = sqlx::query(PLACE).bind(user).bind(ids);
        place.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Whether either of two accounts blocked the other.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_blocked_between(&mut self, one: i32, other: i32) -> Result<bool> {
        let find = "SELECT EXISTS (SELECT FROM user_blocks WHERE (blocker_id, blocked_id)
            IN (($1, $2), ($2, $1)))";
        let find = sqlx::query_scalar(find).bind(one).bind(other);
        Ok(find.fetch_one(&mut *self.0).await?)
    }
}

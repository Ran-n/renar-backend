/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.964530
+ Revised: 	2026/12/25 19:45:14.228342
*/

//! Reviews, blocks and follows as a file has them.

use chrono::{DateTime, Utc};

use crate::{Result, Work};

/// A review out of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredReview {
    /// What it says.
    pub text: String,
    /// Its grade.
    pub rating: i32,
    /// When it was written.
    pub written: Option<DateTime<Utc>>,
    /// When it was last edited.
    pub edited: Option<DateTime<Utc>>,
}

impl Work {
    /// Adds an account's review of a title. False when it has one, which stays.
    ///
    /// # Errors
    ///
    /// When the database fails, or the account or the title is gone; so do all of this file.
    pub async fn restore_review(
        &mut self,
        (user, title): (i32, i32),
        review: &RestoredReview,
    ) -> Result<bool> {
        let add = "INSERT INTO reviews (user_id, title_id, text, rating, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT ON CONSTRAINT uq_review_user_title DO NOTHING";
        let now = Utc::now();
        let add = sqlx::query(add).bind(user).bind(title).bind(&review.text);
        let add = add.bind(review.rating).bind(review.written.unwrap_or(now));
        let add = add.bind(review.edited.unwrap_or(now));
        Ok(add.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Blocks an account ([`Work::block`]) with the date the block was first made. False when it
    /// was blocked already.
    ///
    /// # Errors
    ///
    /// When the database fails, or the account is gone.
    pub async fn restore_block(
        &mut self,
        (by, user): (i32, i32),
        made: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        if !self.block(by, user).await? {
            return Ok(false);
        }
        let date = "UPDATE user_blocks SET created_at = coalesce($3, created_at)
            WHERE blocker_id = $1 AND blocked_id = $2";
        let date = sqlx::query(date).bind(by).bind(user).bind(made);
        date.execute(&mut *self.0).await?;
        Ok(true)
    }

    /// Follows an account. False when it was followed already. The caller holds the pair
    /// ([`Work::lock_pair`]) and knows that neither hides the other.
    ///
    /// # Errors
    ///
    /// When the database fails, or the account is gone.
    pub async fn restore_follow(&mut self, by: i32, user: i32) -> Result<bool> {
        let follow = "INSERT INTO follows (follower_id, followed_id, created_at)
            VALUES ($1, $2, $3) ON CONFLICT ON CONSTRAINT uq_follow_pair DO NOTHING";
        let follow = sqlx::query(follow).bind(by).bind(user).bind(Utc::now());
        Ok(follow.execute(&mut *self.0).await?.rows_affected() > 0)
    }
}

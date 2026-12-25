/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:01:51.059889
+ Revised: 	2026/12/25 18:01:51.059889
*/

//! What an admin changes in an account.

use chrono::{DateTime, Utc};

use crate::{Result, Work};

/// What the verified badge of an account may be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It has it.
    Granted,
    /// It doesn't have it any more.
    Revoked,
    /// Its request for it is over, and nothing else changes.
    Denied,
}

impl Work {
    /// Makes an account premium until a moment, or not at all.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn set_premium(&mut self, id: i32, until: Option<DateTime<Utc>>) -> Result<()> {
        let set = "UPDATE users SET premium_until = $2 WHERE id = $1";
        let set = sqlx::query(set).bind(id).bind(until);
        set.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Decides on the verified badge. A request for it is answered by any verdict.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn judge_verified(&mut self, id: i32, verdict: Verdict) -> Result<()> {
        let judge = "UPDATE users SET verified = coalesce($2, verified),
            verification_requested = false WHERE id = $1";
        let verified = match verdict {
            Verdict::Granted => Some(true),
            Verdict::Revoked => Some(false),
            Verdict::Denied => None,
        };
        let judge = sqlx::query(judge).bind(id).bind(verified);
        judge.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Shows the welcome again at the next sign-in.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn repeat_welcome(&mut self, id: i32) -> Result<()> {
        let repeat = "UPDATE users SET has_seen_welcome = false WHERE id = $1";
        let repeat = sqlx::query(repeat).bind(id);
        repeat.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Suspends an account and cuts its paired phones off.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn suspend(&mut self, id: i32, reason: &str) -> Result<()> {
        let suspend = "UPDATE users SET banned = true, ban_reason = $2 WHERE id = $1";
        let suspend = sqlx::query(suspend).bind(id).bind(reason);
        suspend.execute(&mut *self.0).await?;
        let forget = "DELETE FROM admin_devices WHERE user_id = $1";
        let forget = sqlx::query(forget).bind(id);
        forget.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Lifts an account's suspension.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unsuspend(&mut self, id: i32) -> Result<()> {
        let lift = "UPDATE users SET banned = false, ban_reason = NULL WHERE id = $1";
        let lift = sqlx::query(lift).bind(id);
        lift.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Lets an account write reviews.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn allow_reviews(&mut self, id: i32) -> Result<()> {
        let allow = "INSERT INTO review_whitelist (user_id, created_at) VALUES ($1, $2)
            ON CONFLICT (user_id) DO NOTHING";
        let allow = sqlx::query(allow).bind(id).bind(Utc::now());
        allow.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Stops an account from writing reviews; false when it couldn't.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn forbid_reviews(&mut self, id: i32) -> Result<bool> {
        let forbid = "DELETE FROM review_whitelist WHERE user_id = $1";
        let forbid = sqlx::query(forbid).bind(id);
        Ok(forbid.execute(&mut *self.0).await?.rows_affected() > 0)
    }
}

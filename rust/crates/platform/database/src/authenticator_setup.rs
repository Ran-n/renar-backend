/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.076504
+ Revised: 	2026/12/28 04:43:54.263212
*/

//! Turning an authenticator on and off.
//!
//! The row of an account is only ever cleared, never deleted, so its `version` only goes up: every
//! panel session signed under an older one ends.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// What the database knows of an account's authenticator.
#[derive(Clone, FromRow)]
pub struct Setup {
    /// The secret in use, sealed for the account.
    pub secret_enc: Option<Vec<u8>>,
    /// The one being set up, sealed for the account.
    pub pending_secret_enc: Option<Vec<u8>>,
}

impl Work {
    /// Whether any account has a sealed secret, in use or being set up.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn has_sealed_secrets(&mut self) -> Result<bool> {
        let any = "SELECT EXISTS (SELECT FROM user_authenticators
            WHERE secret_enc IS NOT NULL OR pending_secret_enc IS NOT NULL)";
        Ok(sqlx::query_scalar(any).fetch_one(&mut *self.0).await?)
    }

    /// The account's row, locked until the transaction ends.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_setup(&mut self, user_id: i32) -> Result<Option<Setup>> {
        let lock = "SELECT secret_enc, pending_secret_enc FROM user_authenticators
            WHERE user_id = $1 FOR UPDATE";
        let lock = sqlx::query_as(lock).bind(user_id);
        Ok(lock.fetch_optional(&mut *self.0).await?)
    }

    /// Keeps a new secret until a code from it proves that the app has it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn begin_setup(&mut self, user_id: i32, sealed: &[u8]) -> Result<()> {
        let begin = "INSERT INTO user_authenticators (user_id, pending_secret_enc) VALUES ($1, $2)
            ON CONFLICT (user_id) DO UPDATE SET pending_secret_enc = $2";
        let begin = sqlx::query(begin).bind(user_id).bind(sealed);
        begin.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Turns the secret being set up on. The time step of the code that proved it counts as used.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn finish_setup(&mut self, user_id: i32, step: i64) -> Result<()> {
        let finish = "UPDATE user_authenticators SET secret_enc = pending_secret_enc,
            pending_secret_enc = NULL, version = version + 1, last_step = $2 WHERE user_id = $1";
        let finish = sqlx::query(finish).bind(user_id).bind(step);
        finish.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Ends every session of the app from before `now`, but for the one whose token has this hash.
    /// Read the moment once the account is held, so that a sign-in that was first is older.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn end_sessions(
        &mut self,
        user_id: i32,
        (now, kept): (DateTime<Utc>, Option<&[u8]>),
    ) -> Result<()> {
        let end = "UPDATE user_authenticators SET sessions_since = $2, kept_session = $3
            WHERE user_id = $1";
        let end = sqlx::query(end).bind(user_id).bind(now).bind(kept);
        end.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Forgets the account's authenticator, a set-up under way and its recovery codes; false when
    /// there was nothing to forget.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn clear_authenticator(&mut self, user_id: i32) -> Result<bool> {
        let clear = "UPDATE user_authenticators SET secret_enc = NULL, pending_secret_enc = NULL,
                last_step = NULL, version = version + 1
            WHERE user_id = $1 AND (secret_enc IS NOT NULL OR pending_secret_enc IS NOT NULL)";
        let cleared = sqlx::query(clear)
            .bind(user_id)
            .execute(&mut *self.0)
            .await?;
        if cleared.rows_affected() == 0 {
            return Ok(false);
        }
        self.replace_recovery_codes(user_id, &[]).await?;
        Ok(true)
    }

    /// Stores new recovery codes, by their hashes, and forgets the older ones.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn replace_recovery_codes(&mut self, user_id: i32, hashes: &[String]) -> Result<()> {
        let forget = "DELETE FROM authenticator_recovery_codes WHERE user_id = $1";
        let forget = sqlx::query(forget).bind(user_id);
        forget.execute(&mut *self.0).await?;
        let store = "INSERT INTO authenticator_recovery_codes (user_id, code_hash)
            SELECT $1, unnest($2::text[])";
        let store = sqlx::query(store).bind(user_id).bind(hashes);
        store.execute(&mut *self.0).await?;
        Ok(())
    }

    /// How many recovery codes are left.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn recovery_codes_left(&mut self, user_id: i32) -> Result<i64> {
        let left = "SELECT count(*) FROM authenticator_recovery_codes
            WHERE user_id = $1 AND used_at IS NULL";
        let left = sqlx::query_scalar(left).bind(user_id);
        Ok(left.fetch_one(&mut *self.0).await?)
    }
}

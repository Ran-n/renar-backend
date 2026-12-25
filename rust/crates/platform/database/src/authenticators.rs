/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.208798
+ Revised: 	2026/12/25 14:35:54.208798
*/

//! The authenticators of accounts and their recovery codes.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An authenticator that is on, its row locked until the transaction ends: of two sign-ins with
/// one code, the second sees what the first used.
#[derive(Clone, FromRow)]
pub struct Authenticator {
    /// Its secret, sealed for the account.
    pub secret_enc: Vec<u8>,
    /// The time step of the last code used.
    pub last_step: Option<i64>,
}

impl Work {
    /// The account's authenticator, locked, if it has one turned on.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_authenticator(&mut self, user_id: i32) -> Result<Option<Authenticator>> {
        let lock = "SELECT secret_enc, last_step FROM user_authenticators
            WHERE user_id = $1 AND secret_enc IS NOT NULL FOR UPDATE";
        let lock = sqlx::query_as(lock).bind(user_id);
        Ok(lock.fetch_optional(&mut *self.0).await?)
    }

    /// Writes down the time step of a code, so it isn't good again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn use_step(&mut self, user_id: i32, step: i64) -> Result<()> {
        let mark = "UPDATE user_authenticators SET last_step = $2 WHERE user_id = $1";
        sqlx::query(mark)
            .bind(user_id)
            .bind(step)
            .execute(&mut *self.0)
            .await?;
        Ok(())
    }

    /// Uses up a recovery code: how many are left, or `None` when it isn't one that is.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn spend_recovery_code(
        &mut self,
        (user_id, code_hash): (i32, &str),
        now: DateTime<Utc>,
    ) -> Result<Option<i64>> {
        let spend = "UPDATE authenticator_recovery_codes SET used_at = $3
            WHERE user_id = $1 AND code_hash = $2 AND used_at IS NULL";
        let spend = sqlx::query(spend).bind(user_id).bind(code_hash).bind(now);
        if spend.execute(&mut *self.0).await?.rows_affected() != 1 {
            return Ok(None);
        }
        let left = "SELECT count(*) FROM authenticator_recovery_codes
            WHERE user_id = $1 AND used_at IS NULL";
        Ok(Some(
            sqlx::query_scalar(left)
                .bind(user_id)
                .fetch_one(&mut *self.0)
                .await?,
        ))
    }
}

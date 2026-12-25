/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.144979
+ Revised: 	2026/12/25 15:41:05.845495
*/

//! The codes mailed to prove that an address is someone's.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// A code that was mailed and not used yet.
#[derive(Clone, FromRow)]
pub struct MailedCode {
    /// Its number.
    pub id: i32,
    /// The bcrypt hash of the code.
    pub code_hash: String,
    /// What it confirms.
    pub purpose: String,
    /// Wrong guesses at it so far.
    pub attempts: i32,
    /// Until when it is good.
    pub expires_at: DateTime<Utc>,
}

/// A code to be mailed.
#[derive(Clone)]
pub struct NewCode<'a> {
    /// Whose it is.
    pub user_id: i32,
    /// The bcrypt hash of the code.
    pub code_hash: &'a str,
    /// What it confirms.
    pub purpose: &'static str,
    /// Until when it is good.
    pub expires_at: DateTime<Utc>,
}

impl Work {
    /// Uses up the account's codes for these purposes.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn void_codes(&mut self, user_id: i32, purposes: &[&str]) -> Result<()> {
        let void = "UPDATE email_confirmation_codes SET consumed_at = $3
            WHERE user_id = $1 AND purpose = ANY ($2) AND consumed_at IS NULL";
        let void = sqlx::query(void).bind(user_id).bind(purposes);
        void.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Stores a new code.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_code(&mut self, new: &NewCode<'_>) -> Result<()> {
        let add = "INSERT INTO email_confirmation_codes
            (user_id, code_hash, purpose, attempts, created_at, expires_at)
            VALUES ($1, $2, $3, 0, $4, $5)";
        let add = sqlx::query(add)
            .bind(new.user_id)
            .bind(new.code_hash)
            .bind(new.purpose);
        add.bind(Utc::now())
            .bind(new.expires_at)
            .execute(&mut *self.0)
            .await?;
        Ok(())
    }

    /// The account's newest unused code, locked until the transaction ends, so guesses made at
    /// once each count.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_newest_code(&mut self, user_id: i32) -> Result<Option<MailedCode>> {
        let lock = "SELECT id, code_hash, purpose, attempts, expires_at
            FROM email_confirmation_codes WHERE user_id = $1 AND consumed_at IS NULL
            ORDER BY created_at DESC LIMIT 1 FOR UPDATE";
        let lock = sqlx::query_as(lock).bind(user_id);
        Ok(lock.fetch_optional(&mut *self.0).await?)
    }

    /// Uses a code up.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn use_code(&mut self, id: i32) -> Result<()> {
        let mark = "UPDATE email_confirmation_codes SET consumed_at = $2 WHERE id = $1";
        let mark = sqlx::query(mark).bind(id).bind(Utc::now());
        mark.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Counts a wrong guess at a code.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn count_wrong_code(&mut self, id: i32) -> Result<()> {
        let count = "UPDATE email_confirmation_codes SET attempts = attempts + 1 WHERE id = $1";
        sqlx::query(count).bind(id).execute(&mut *self.0).await?;
        Ok(())
    }

    /// The purpose of the account's newest unused code.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn newest_code_purpose(&mut self, user_id: i32) -> Result<Option<String>> {
        let newest = "SELECT purpose FROM email_confirmation_codes
            WHERE user_id = $1 AND consumed_at IS NULL ORDER BY created_at DESC LIMIT 1";
        let newest = sqlx::query_scalar(newest).bind(user_id);
        Ok(newest.fetch_optional(&mut *self.0).await?)
    }
}

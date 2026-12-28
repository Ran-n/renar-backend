/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.144979
+ Revised: 	2026/12/28 06:30:08.082490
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
    /// The hash of the address it goes to.
    pub address_hash: &'a [u8],
}

/// The most codes mailed since a moment, for one account and to one address.
#[derive(Debug, Clone, Copy)]
pub struct MailLimits {
    /// The moment.
    pub since: DateTime<Utc>,
    /// The most of an account.
    pub of_account: i64,
    /// The most to an address, whichever accounts asked and whatever for.
    pub to_address: i64,
    /// The most to an address that one account asked for.
    pub to_address_of_account: i64,
    /// The most to an address for one purpose, whichever accounts asked.
    pub to_address_for_purpose: i64,
}

/// A code that somebody asks for.
#[derive(Debug, Clone, Copy)]
pub struct Mailing<'a> {
    /// The account that asks.
    pub user_id: i32,
    /// The hash of the address it would go to.
    pub address_hash: &'a [u8],
    /// What it would confirm.
    pub purpose: &'static str,
}

impl Work {
    /// When the first of those codes was mailed that use up a limit of this one: it may go so long
    /// after that as the limits look back. The latest where several limits are used up, and none when
    /// none is. Codes to one address take turns from here on until the transaction ends, so that two
    /// at once are both counted.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn mail_spent_since(
        &mut self,
        mailing: Mailing<'_>,
        limits: MailLimits,
    ) -> Result<Option<DateTime<Utc>>> {
        let hold = "SELECT pg_advisory_xact_lock(hashtextextended(encode($1, 'hex'), 0))";
        let hold = sqlx::query(hold).bind(mailing.address_hash);
        hold.execute(&mut *self.0).await?;
        let first = "SELECT greatest(
            (SELECT created_at FROM email_confirmation_codes WHERE user_id = $1 AND created_at > $5
                ORDER BY created_at DESC OFFSET $2 - 1 LIMIT 1),
            (SELECT created_at FROM email_confirmation_codes
                WHERE address_hash = $3 AND created_at > $5
                ORDER BY created_at DESC OFFSET $4 - 1 LIMIT 1),
            (SELECT created_at FROM email_confirmation_codes
                WHERE address_hash = $3 AND created_at > $5 AND user_id = $1
                ORDER BY created_at DESC OFFSET $6 - 1 LIMIT 1),
            (SELECT created_at FROM email_confirmation_codes
                WHERE address_hash = $3 AND created_at > $5 AND purpose = $8
                ORDER BY created_at DESC OFFSET $7 - 1 LIMIT 1))";
        let first = sqlx::query_scalar(first)
            .bind(mailing.user_id)
            .bind(limits.of_account)
            .bind(mailing.address_hash)
            .bind(limits.to_address)
            .bind(limits.since)
            .bind(limits.to_address_of_account)
            .bind(limits.to_address_for_purpose)
            .bind(mailing.purpose);
        Ok(first.fetch_one(&mut *self.0).await?)
    }

    /// Whether more than `most` codes were mailed since a moment, to anyone.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn mailed_more_than(&mut self, most: i64, since: DateTime<Utc>) -> Result<bool> {
        let more = "SELECT EXISTS (SELECT FROM email_confirmation_codes WHERE created_at > $2
            ORDER BY created_at OFFSET $1)";
        let more = sqlx::query_scalar(more).bind(most).bind(since);
        Ok(more.fetch_one(&mut *self.0).await?)
    }

    /// Uses up the account's codes for these purposes.
    ///
    /// # Errors
    ///
    /// When the database fails.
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
            (user_id, code_hash, purpose, attempts, created_at, expires_at, address_hash)
            VALUES ($1, $2, $3, 0, $4, $5, $6)";
        let add = sqlx::query(add)
            .bind(new.user_id)
            .bind(new.code_hash)
            .bind(new.purpose);
        add.bind(Utc::now())
            .bind(new.expires_at)
            .bind(new.address_hash)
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

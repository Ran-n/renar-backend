/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.394940
+ Revised: 	2026/12/27 23:59:23.504888
*/

//! Making accounts, and which names and addresses are free.

use chrono::{DateTime, Utc};

use crate::{Failure, Result, Work};

/// The unique indexes behind a name.
pub const NAME_INDEXES: &[&str] = &["ix_users_username", "ix_users_username_key"];
/// The unique indexes behind an address.
pub const EMAIL_INDEXES: &[&str] = &["ix_users_email", "ix_users_email_key"];
/// Both.
pub const IDENTITY_INDEXES: &[&str] = &[
    "ix_users_username",
    "ix_users_username_key",
    "ix_users_email",
    "ix_users_email_key",
];

/// An account to be made.
#[derive(Clone)]
pub struct NewAccount<'a> {
    /// Its name.
    pub username: &'a str,
    /// The form of its name that no two accounts share.
    pub username_key: &'a str,
    /// Its address, in its stored form.
    pub email: &'a str,
    /// The form of its address that no two accounts share.
    pub email_key: &'a str,
    /// The hash of its password.
    pub password_hash: &'a str,
    /// Whether its address counts as confirmed though nobody proved it.
    pub is_waved_through: bool,
    /// When its owner accepted the terms, if anyone did.
    pub terms_accepted_at: Option<DateTime<Utc>>,
}

impl Work {
    /// Whether an account has a name with this key.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn name_is_taken(&mut self, key: &str) -> Result<bool> {
        let taken = "SELECT EXISTS (SELECT FROM users WHERE username_key = $1)";
        Ok(sqlx::query_scalar(taken)
            .bind(key)
            .fetch_one(&mut *self.0)
            .await?)
    }

    /// Whether an account gave up a name with this key at `since` or after: it was deleted, or got
    /// another name. One that asks for its own former name (`by`) may have it back.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn name_is_cooling(
        &mut self,
        (key, by): (&str, Option<i32>),
        since: DateTime<Utc>,
    ) -> Result<bool> {
        let cooling = "SELECT EXISTS (SELECT FROM released_usernames
            WHERE username_key = $1 AND released_at >= $2
                AND ($3::int IS NULL OR user_id IS DISTINCT FROM $3))";
        Ok(sqlx::query_scalar(cooling)
            .bind(key)
            .bind(since)
            .bind(by)
            .fetch_one(&mut *self.0)
            .await?)
    }

    /// Whether an account has an address with this key.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn email_is_taken(&mut self, key: &str) -> Result<bool> {
        let taken = "SELECT EXISTS (SELECT FROM users WHERE email_key = $1)";
        Ok(sqlx::query_scalar(taken)
            .bind(key)
            .fetch_one(&mut *self.0)
            .await?)
    }

    /// Makes an account and gives its number.
    ///
    /// # Errors
    ///
    /// When the database fails, or another request took the name or the address first
    /// ([`Failure::is_duplicate_of`]).
    pub async fn add_account(&mut self, new: &NewAccount<'_>) -> Result<i32, Failure> {
        let add = "INSERT INTO users (username, username_key, email, email_key, password_hash,
                created_at, email_confirmed, email_confirmation_bypassed, terms_accepted_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8) RETURNING id";
        let add = sqlx::query_scalar(add)
            .bind(new.username)
            .bind(new.username_key)
            .bind(new.email)
            .bind(new.email_key);
        let add = add
            .bind(new.password_hash)
            .bind(Utc::now())
            .bind(new.is_waved_through)
            .bind(new.terms_accepted_at);
        Ok(add.fetch_one(&mut *self.0).await?)
    }
}

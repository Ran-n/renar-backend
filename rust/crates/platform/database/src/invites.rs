/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.207617
+ Revised: 	2026/12/25 15:41:05.918569
*/

//! Invite codes, which let someone sign up while the site is by invitation only.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An invite.
#[derive(Clone, FromRow)]
pub struct Invite {
    /// Its number. Log this, never the code: whoever has the code can sign up.
    pub id: i32,
    /// How often it may be used, if not for ever.
    pub max_uses: Option<i32>,
    /// How often it was.
    pub uses: i32,
    /// Until when it is good, if not for ever.
    pub expires_at: Option<DateTime<Utc>>,
    /// Whether an admin took it back.
    pub revoked: bool,
}

/// An invite to be made.
#[derive(Clone)]
pub struct NewInvite<'a> {
    /// The code.
    pub code: &'a str,
    /// The admin who makes it.
    pub admin: &'a str,
    /// How often it may be used, if not for ever.
    pub max_uses: Option<i32>,
    /// Until when it is good, if not for ever.
    pub expires_at: Option<DateTime<Utc>>,
}

impl Work {
    /// The invite with this code, locked until the transaction ends: of two sign-ups with one
    /// use left, the second sees what the first did.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn lock_invite(&mut self, code: &str) -> Result<Option<Invite>> {
        let lock = "SELECT id, max_uses, uses, expires_at, revoked FROM invite_codes
            WHERE code = $1 FOR UPDATE";
        let lock = sqlx::query_as(lock).bind(code);
        Ok(lock.fetch_optional(&mut *self.0).await?)
    }

    /// Counts a use.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn use_invite(&mut self, id: i32, now: DateTime<Utc>) -> Result<()> {
        let count = "UPDATE invite_codes SET uses = uses + 1, last_used_at = $2 WHERE id = $1";
        sqlx::query(count)
            .bind(id)
            .bind(now)
            .execute(&mut *self.0)
            .await?;
        Ok(())
    }

    /// Makes an invite and gives its number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_invite(&mut self, new: &NewInvite<'_>) -> Result<i32> {
        let add = "INSERT INTO invite_codes
                (code, created_by_admin, max_uses, uses, expires_at, revoked, created_at)
            VALUES ($1, $2, $3, 0, $4, false, $5) RETURNING id";
        let add = sqlx::query_scalar(add)
            .bind(new.code)
            .bind(new.admin)
            .bind(new.max_uses);
        let add = add.bind(new.expires_at).bind(Utc::now());
        Ok(add.fetch_one(&mut *self.0).await?)
    }
}

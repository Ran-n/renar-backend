/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.190421
+ Revised: 	2026/12/25 18:34:03.190421
*/

//! The invite codes, as the panel lists and changes them. [`Work::add_invite`] makes them.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An invite code, with who made it.
#[derive(Clone, FromRow)]
pub struct ListedInvite {
    /// Its number. Log this, never the code: whoever has the code can sign up.
    pub id: i32,
    /// The code.
    pub code: String,
    /// The account or the admin that made it, or nothing.
    pub maker: String,
    /// How often it may be used, if not for ever.
    pub max_uses: Option<i32>,
    /// How often it was.
    pub uses: i32,
    /// Until when it is good, if not for ever.
    pub expires_at: Option<DateTime<Utc>>,
    /// Whether an admin took it back.
    pub revoked: bool,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was last used.
    pub last_used_at: Option<DateTime<Utc>>,
}

/// What an admin does with an invite code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteChange {
    /// Takes it back.
    Revoke,
    /// Undoes that.
    Restore,
    /// Makes one that ran out good until a new day, or for ever, and unused.
    Renew(Option<DateTime<Utc>>),
    /// Makes it unused.
    ResetUses,
    /// Removes it for good.
    Delete,
}

impl Work {
    /// Every invite code, the newest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn invites(&mut self) -> Result<Vec<ListedInvite>> {
        let list = "SELECT invite_codes.id, code, max_uses, uses, expires_at, revoked,
                invite_codes.created_at, last_used_at,
                coalesce(username, created_by_admin, '') AS maker
            FROM invite_codes LEFT JOIN users ON users.id = created_by_user_id
            ORDER BY invite_codes.created_at DESC, invite_codes.id";
        Ok(sqlx::query_as(list).fetch_all(&mut *self.0).await?)
    }

    /// Changes an invite code; false when there is none with this number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn change_invite(&mut self, id: i64, change: InviteChange) -> Result<bool> {
        let statement = match change {
            InviteChange::Revoke => {
                "UPDATE invite_codes SET revoked = true WHERE id = $1::bigint::integer"
            }
            InviteChange::Restore => {
                "UPDATE invite_codes SET revoked = false WHERE id = $1::bigint::integer"
            }
            InviteChange::Renew(_) => {
                "UPDATE invite_codes SET expires_at = $2, uses = 0 WHERE id = $1::bigint::integer"
            }
            InviteChange::ResetUses => {
                "UPDATE invite_codes SET uses = 0 WHERE id = $1::bigint::integer"
            }
            InviteChange::Delete => "DELETE FROM invite_codes WHERE id = $1::bigint::integer",
        };
        let mut statement = sqlx::query(statement).bind(id);
        if let InviteChange::Renew(until) = change {
            statement = statement.bind(until);
        }
        let changed = statement.execute(&mut *self.0).await?;
        Ok(changed.rows_affected() > 0)
    }

    /// Whether there is an invite code with this number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_invite(&mut self, id: i64) -> Result<bool> {
        let find = "SELECT EXISTS (SELECT FROM invite_codes WHERE id = $1::bigint::integer)";
        let find = sqlx::query_scalar(find).bind(id);
        Ok(find.fetch_one(&mut *self.0).await?)
    }
}

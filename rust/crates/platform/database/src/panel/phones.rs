/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:50:54.034336
+ Revised: 	2026/12/26 01:26:08.295992
*/

//! Phones paired with accounts that have a role.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::Holder;
use crate::{Result, Work};

/// A paired phone.
#[derive(Debug, Clone, FromRow)]
pub struct Phone {
    /// Its id.
    pub id: i32,
    /// Whose it is.
    pub user_id: i32,
    /// What it calls itself.
    pub name: String,
    /// The key it signs with (DER).
    pub public_key: Vec<u8>,
    /// When it was paired.
    pub created_at: DateTime<Utc>,
    /// When it last signed in.
    pub last_used_at: Option<DateTime<Utc>>,
    /// When its owner said that it is theirs.
    pub acknowledged_at: Option<DateTime<Utc>>,
}

impl Work {
    /// The phones of an account, the oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn phones_of(&mut self, user_id: i32) -> Result<Vec<Phone>> {
        let find = "SELECT * FROM admin_devices WHERE user_id = $1 ORDER BY id";
        let find = sqlx::query_as(find).bind(user_id);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// Whether the phone is this account's.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn owns_phone(&mut self, user_id: i32, phone_id: i32) -> Result<bool> {
        let find = "SELECT EXISTS (SELECT FROM admin_devices WHERE id = $1 AND user_id = $2)";
        let find = sqlx::query_scalar(find).bind(phone_id).bind(user_id);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    /// The phone, if its account may sign in.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn usable_phone(&mut self, phone_id: i32) -> Result<Option<Phone>> {
        let find = "SELECT d.* FROM admin_devices d JOIN users u ON u.id = d.user_id
            WHERE d.id = $1 AND NOT u.banned AND u.deletion_requested_at IS NULL";
        let find = sqlx::query_as(find).bind(phone_id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Locks the account's role until the transaction ends, so only one phone is paired with it
    /// at a time, and keeps the account as it is: a change of its password waits, and then finds
    /// the new phone to forget. None when it has no role, or can't sign in.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_for_pairing(&mut self, user_id: i32) -> Result<Option<Holder>> {
        let lock = "SELECT user_id FROM admin_accounts WHERE user_id = $1 FOR UPDATE";
        let lock = sqlx::query_scalar::<_, i32>(lock).bind(user_id);
        lock.fetch_optional(&mut *self.0).await?;
        let keep = sqlx::query("SELECT id FROM users WHERE id = $1 FOR SHARE");
        keep.bind(user_id).execute(&mut *self.0).await?;
        // Read apart: the statements that waited still see the other tables as they were before.
        let holder = self.holder(user_id).await?;
        Ok(holder.filter(|holder| holder.may_sign_in))
    }

    /// Stores a phone and gives its id.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_phone(&mut self, user_id: i32, (name, key): (&str, &[u8])) -> Result<i32> {
        let add = "INSERT INTO admin_devices (user_id, name, public_key, created_at)
            VALUES ($1, $2, $3, $4) RETURNING id";
        let add = sqlx::query_scalar(add).bind(user_id).bind(name).bind(key);
        Ok(add.bind(Utc::now()).fetch_one(&mut *self.0).await?)
    }

    /// Writes down that a phone signed in.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_phone_use(&mut self, phone_id: i32) -> Result<()> {
        let note = "UPDATE admin_devices SET last_used_at = $2 WHERE id = $1";
        let note = sqlx::query(note).bind(phone_id).bind(Utc::now());
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Marks an account's phone as known to its owner; false when there is no such new phone.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn acknowledge_phone(&mut self, user_id: i32, phone_id: i64) -> Result<bool> {
        let mark = "UPDATE admin_devices SET acknowledged_at = $3
            WHERE id = $1::bigint::integer AND user_id = $2 AND acknowledged_at IS NULL";
        let mark = sqlx::query(mark).bind(phone_id).bind(user_id);
        let marked = mark.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(marked.rows_affected() == 1)
    }

    /// Cuts every phone of an account off, and gives how many there were. The caller holds the
    /// account, so one that is being paired ([`Work::lock_for_pairing`]) goes too.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn forget_phones(&mut self, user_id: i32) -> Result<u64> {
        let forget = "DELETE FROM admin_devices WHERE user_id = $1";
        let forget = sqlx::query(forget).bind(user_id);
        Ok(forget.execute(&mut *self.0).await?.rows_affected())
    }

    /// Cuts an account's phone off; false when it isn't its.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn remove_phone(&mut self, user_id: i32, phone_id: i64) -> Result<bool> {
        let remove = "DELETE FROM admin_devices
            WHERE id = $1::bigint::integer AND user_id = $2";
        let remove = sqlx::query(remove).bind(phone_id).bind(user_id);
        Ok(remove.execute(&mut *self.0).await?.rows_affected() == 1)
    }
}

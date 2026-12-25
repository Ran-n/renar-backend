/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:33.218295
+ Revised: 	2026/12/25 17:08:55.002618
*/

//! Someone's list of notifications. [`Work::notify`] adds to it.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::Slice;
use crate::{Result, Work};

/// Which of someone's notifications are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Listed {
    /// Every one.
    #[default]
    All,
    /// Those not yet seen.
    Unread,
}

/// A notification.
#[derive(Debug, Clone, FromRow)]
pub struct NotificationRow {
    /// Its number.
    pub id: i32,
    /// What it is about.
    pub kind: String,
    /// Its first line.
    pub title: String,
    /// The rest.
    pub body: String,
    /// The entry it is about.
    pub media_item_id: Option<i32>,
    /// The season it is about.
    pub season: Option<i32>,
    /// The episode it is about.
    pub episode: Option<i32>,
    /// Whether its owner saw it.
    pub read: bool,
    /// When it was made.
    pub created_at: DateTime<Utc>,
}

impl Work {
    /// One page of someone's notifications, the newest first, all of them or the unread ones.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn notifications(
        &mut self,
        (user, listed): (i32, Listed),
        slice: Slice,
    ) -> Result<Vec<NotificationRow>> {
        // The number breaks ties, so pages never overlap.
        let list = "SELECT id, kind, title, body, media_item_id, season, episode, read, created_at
            FROM notifications WHERE user_id = $1 AND NOT (read AND $2)
            ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4";
        let list = sqlx::query_as(list)
            .bind(user)
            .bind(listed == Listed::Unread);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// How many someone hasn't seen.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unread_count(&mut self, user: i32) -> Result<i64> {
        let count = "SELECT count(*) FROM notifications WHERE user_id = $1 AND NOT read";
        let count = sqlx::query_scalar(count).bind(user);
        Ok(count.fetch_one(&mut *self.0).await?)
    }

    /// Marks one of someone's notifications read. False when it isn't one of theirs.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits none.
    pub async fn mark_read(&mut self, user: i32, id: i64) -> Result<bool> {
        let mark = "UPDATE notifications SET read = true
            WHERE id = $1::bigint::integer AND user_id = $2";
        let mark = sqlx::query(mark).bind(id).bind(user);
        Ok(mark.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Marks all of someone's read.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn mark_all_read(&mut self, user: i32) -> Result<()> {
        let mark = "UPDATE notifications SET read = true WHERE user_id = $1 AND NOT read";
        sqlx::query(mark).bind(user).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Deletes one of someone's notifications. False when it isn't one of theirs.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits none.
    pub async fn delete_notification(&mut self, user: i32, id: i64) -> Result<bool> {
        let delete = "DELETE FROM notifications WHERE id = $1::bigint::integer AND user_id = $2";
        let delete = sqlx::query(delete).bind(id).bind(user);
        Ok(delete.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Deletes all of someone's.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_notifications(&mut self, user: i32) -> Result<()> {
        let delete = "DELETE FROM notifications WHERE user_id = $1";
        sqlx::query(delete).bind(user).execute(&mut *self.0).await?;
        Ok(())
    }
}

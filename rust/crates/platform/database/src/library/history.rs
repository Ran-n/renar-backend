/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.203909
+ Revised: 	2026/12/25 17:01:23.203909
*/

//! The statuses an entry has had. A trigger writes the rows; here they are read, and dated for
//! imports, which must not invent a moment: a status they set is dated "unknown" unless their
//! file says when. The rows' numbers follow the order they were written in.

use chrono::{DateTime, Utc};
use renar_model_library::Status;

use crate::{Result, Work};

impl Work {
    /// A page of an entry's statuses, newest first, each with the moment it was set.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn status_history(
        &mut self,
        entry: i32,
        (limit, offset): (i64, i64),
    ) -> Result<Vec<(String, Option<DateTime<Utc>>)>> {
        let list = "SELECT status::text, changed_at FROM status_changes WHERE media_item_id = $1
            ORDER BY id DESC LIMIT $2 OFFSET $3";
        let list = sqlx::query_as(list).bind(entry).bind(limit).bind(offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Dates the status an import just set. With no moment, every row this transaction wrote for
    /// the entry loses its date: an import may set one status several times, and each is a guess.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn date_latest_status(
        &mut self,
        entry: i32,
        when: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let date = if when.is_some() {
            "UPDATE status_changes SET changed_at = $2 WHERE id = (SELECT id FROM status_changes
                WHERE media_item_id = $1 ORDER BY id DESC LIMIT 1)"
        } else {
            "UPDATE status_changes SET changed_at = $2
                WHERE media_item_id = $1 AND changed_at >= transaction_timestamp()"
        };
        let date = sqlx::query(date).bind(entry).bind(when);
        date.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Puts these statuses, oldest first, in the place of an entry's history.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn replace_history(
        &mut self,
        entry: i32,
        rows: &[(Status, Option<DateTime<Utc>>)],
    ) -> Result<()> {
        let clear = sqlx::query("DELETE FROM status_changes WHERE media_item_id = $1").bind(entry);
        clear.execute(&mut *self.0).await?;
        let names: Vec<&str> = rows.iter().map(|(status, _)| status.name()).collect();
        let moments: Vec<Option<DateTime<Utc>>> = rows.iter().map(|(_, at)| *at).collect();
        let write = "INSERT INTO status_changes (media_item_id, status, changed_at)
            SELECT $1, name::watchstatus, at
            FROM unnest($2::text[], $3::timestamptz[]) WITH ORDINALITY AS given (name, at, place)
            ORDER BY place";
        let write = sqlx::query(write).bind(entry).bind(names).bind(moments);
        write.execute(&mut *self.0).await?;
        Ok(())
    }
}

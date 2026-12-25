/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.291598
+ Revised: 	2026/12/25 17:01:23.291598
*/

//! The row lock every writer of one list's items takes first, the app and an import alike, so the
//! most a list holds stays kept when two of them run at once.

use crate::{Result, Work};

impl Work {
    /// Keeps others from adding to a list until this transaction ends. False when it was deleted
    /// meanwhile.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_list(&mut self, list: i32) -> Result<bool> {
        let lock = "SELECT id FROM lists WHERE id = $1 FOR UPDATE";
        let lock = sqlx::query_scalar(lock).bind(list);
        let found: Option<i32> = lock.fetch_optional(&mut *self.0).await?;
        Ok(found.is_some())
    }
}

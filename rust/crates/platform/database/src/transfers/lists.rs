/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.902115
+ Revised: 	2026/12/25 19:45:14.172901
*/

//! Lists of titles as a file has them.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// A list of an account that has the name of one in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct SameName {
    /// The list.
    pub id: i32,
    /// When it was made.
    pub created_at: DateTime<Utc>,
}

impl Work {
    /// The lists of an account with this name, the oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn lists_named(&mut self, user: i32, name: &str) -> Result<Vec<SameName>> {
        let list = "SELECT id, created_at FROM lists WHERE user_id = $1 AND name = $2
            ORDER BY created_at, id";
        let list = sqlx::query_as(list).bind(user).bind(name);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Makes a list with the dates a file gives it: when it was made and last renamed.
    ///
    /// # Errors
    ///
    /// When the database fails, or the account is gone.
    pub async fn restore_list(
        &mut self,
        (user, name): (i32, &str),
        (made, renamed): (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    ) -> Result<i32> {
        let add = "INSERT INTO lists (user_id, name, created_at, updated_at)
            VALUES ($1, $2, $3, $4) RETURNING id";
        let now = Utc::now();
        let add = sqlx::query_scalar(add).bind(user).bind(name);
        let add = add.bind(made.unwrap_or(now)).bind(renamed.unwrap_or(now));
        Ok(add.fetch_one(&mut *self.0).await?)
    }

    /// Those of these titles that are still there, none of which goes away until this transaction
    /// ends.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_titles(&mut self, titles: &[i32]) -> Result<Vec<i32>> {
        let hold = "SELECT id FROM titles WHERE id = ANY($1) ORDER BY id FOR KEY SHARE";
        let hold = sqlx::query_scalar(hold).bind(titles);
        Ok(hold.fetch_all(&mut *self.0).await?)
    }

    /// The titles in a list.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn titles_in_list(&mut self, list: i32) -> Result<Vec<i32>> {
        let find = "SELECT title_id FROM list_items WHERE list_id = $1 ORDER BY position, id";
        let find = sqlx::query_scalar(find).bind(list);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// Adds titles at the end of a list, in this order. The caller holds the list
    /// ([`Work::lock_list`]) and leaves out those it has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn fill_list(&mut self, list: i32, titles: &[i32]) -> Result<()> {
        let add = "INSERT INTO list_items (list_id, title_id, position, created_at)
            SELECT $1, title, place - 1 + (SELECT coalesce(max(position), -1) + 1
                FROM list_items WHERE list_id = $1), $3
            FROM unnest($2::int[]) WITH ORDINALITY AS given (title, place) ORDER BY place";
        let add = sqlx::query(add).bind(list).bind(titles).bind(Utc::now());
        add.execute(&mut *self.0).await?;
        Ok(())
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:34.183862
+ Revised: 	2026/12/25 17:08:55.190062
*/

//! Entries of other people's libraries: one account's, and those of everyone someone follows.

use super::Slice;
use crate::library::{Entry, select_entries};
use crate::{Result, Work};

impl Work {
    /// One page of an account's library, the last changed first. Who may see it is the caller's
    /// to check.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn library_of(&mut self, user: i32, slice: Slice) -> Result<Vec<Entry>> {
        let list = concat!(
            select_entries!(),
            "WHERE media_items.user_id = $1
            ORDER BY media_items.updated_at DESC, media_items.id DESC LIMIT $2 OFFSET $3"
        );
        let list = sqlx::query_as(list).bind(user);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// One page of the entries of those `reader` follows and may see, the last changed first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn feed(&mut self, reader: i32, slice: Slice) -> Result<Vec<Entry>> {
        let list = concat!(
            select_entries!(),
            "WHERE media_items.user_id IN
                (SELECT followed_id FROM follows WHERE follower_id = $1) AND ",
            shown_to_reader!("media_items.user_id"),
            " ORDER BY media_items.updated_at DESC, media_items.id DESC LIMIT $2 OFFSET $3"
        );
        let list = sqlx::query_as(list).bind(reader);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

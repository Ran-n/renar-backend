/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:32.453658
+ Revised: 	2026/12/27 23:59:23.628457
*/

//! Who follows whom, and who blocked whom.

use chrono::Utc;

use super::Slice;
use crate::{Result, Work};

/// Which side of an account's follows a list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Those it follows.
    Following,
    /// Those who follow it.
    Followers,
}

impl Work {
    /// Holds the lock of two accounts until the transaction ends. Following and blocking both take
    /// it before they look, so a follow can't miss a block being made and land after it. The
    /// Python server takes the same lock.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn lock_pair(&mut self, one: i32, other: i32) -> Result<()> {
        let lock = "SELECT pg_advisory_xact_lock($1, $2)";
        let lock = sqlx::query(lock).bind(one.min(other)).bind(one.max(other));
        lock.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Follows an account, unless that is so already.
    ///
    /// # Errors
    ///
    /// When the database fails, or one of the two was deleted.
    pub async fn follow(&mut self, by: i32, user: i32) -> Result<()> {
        let follow = "INSERT INTO follows (follower_id, followed_id, created_at)
            SELECT $1, $2, $3::timestamptz WHERE NOT EXISTS
                (SELECT FROM follows WHERE follower_id = $1 AND followed_id = $2)
            ON CONFLICT ON CONSTRAINT uq_follow_pair DO NOTHING";
        let follow = sqlx::query(follow).bind(by).bind(user);
        follow.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Stops following.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unfollow(&mut self, by: i32, user: i32) -> Result<()> {
        let unfollow = "DELETE FROM follows WHERE follower_id = $1 AND followed_id = $2";
        let unfollow = sqlx::query(unfollow).bind(by).bind(user);
        unfollow.execute(&mut *self.0).await?;
        Ok(())
    }

    /// One page of the accounts on a side of `user`'s follows as `reader` sees it, newest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn follow_list(
        &mut self,
        reader: i32,
        (user, side): (i32, Side),
        slice: Slice,
    ) -> Result<Vec<i32>> {
        let list = match side {
            Side::Following => concat!(
                "SELECT followed_id FROM follows WHERE follower_id = $2 AND ",
                shown_to_reader!("follows.followed_id"),
                " ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4"
            ),
            Side::Followers => concat!(
                "SELECT follower_id FROM follows WHERE followed_id = $2 AND ",
                shown_to_reader!("follows.follower_id"),
                " ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4"
            ),
        };
        let list = sqlx::query_scalar(list).bind(reader).bind(user);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Whether there is an account of this number.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits no account.
    pub async fn account_exists(&mut self, id: i64) -> Result<bool> {
        let find = "SELECT EXISTS (SELECT FROM users WHERE id = $1::bigint::integer)";
        let find = sqlx::query_scalar(find).bind(id);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    /// Whether an account is suspended; none when there is none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_suspended(&mut self, id: i32) -> Result<Option<bool>> {
        let find = sqlx::query_scalar("SELECT banned FROM users WHERE id = $1").bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Blocks an account and ends any follow between the two. False when it was blocked already.
    /// Take [`Work::lock_pair`] first.
    ///
    /// # Errors
    ///
    /// When the database fails, or one of the two was deleted.
    pub async fn block(&mut self, by: i32, user: i32) -> Result<bool> {
        let block = "INSERT INTO user_blocks (blocker_id, blocked_id, created_at)
            SELECT $1, $2, $3::timestamptz WHERE NOT EXISTS
                (SELECT FROM user_blocks WHERE blocker_id = $1 AND blocked_id = $2)
            ON CONFLICT ON CONSTRAINT uq_user_block_pair DO NOTHING";
        let block = sqlx::query(block).bind(by).bind(user);
        let made = block.bind(Utc::now()).execute(&mut *self.0).await?;
        if made.rows_affected() == 0 {
            return Ok(false);
        }
        let part = "DELETE FROM follows WHERE (follower_id = $1 AND followed_id = $2)
            OR (follower_id = $2 AND followed_id = $1)";
        let part = sqlx::query(part).bind(by).bind(user);
        part.execute(&mut *self.0).await?;
        Ok(true)
    }

    /// Takes back a block. The follows it ended stay ended. Whether there was one.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits no account.
    pub async fn unblock(&mut self, by: i32, user: i64) -> Result<bool> {
        let unblock =
            "DELETE FROM user_blocks WHERE blocker_id = $1 AND blocked_id = $2::bigint::integer";
        let unblock = sqlx::query(unblock).bind(by).bind(user);
        let gone = unblock.execute(&mut *self.0).await?;
        Ok(gone.rows_affected() > 0)
    }

    /// One page of those `blocker` blocked, the newest block first. A suspended account is left
    /// out while it is.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn blocked_list(&mut self, blocker: i32, slice: Slice) -> Result<Vec<i32>> {
        let list = "SELECT blocked_id FROM user_blocks JOIN users ON users.id = blocked_id
            WHERE blocker_id = $1 AND NOT users.banned
            ORDER BY user_blocks.created_at DESC, user_blocks.id DESC LIMIT $2 OFFSET $3";
        let list = sqlx::query_scalar(list).bind(blocker);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

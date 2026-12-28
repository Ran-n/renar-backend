/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.836422
+ Revised: 	2026/12/28 08:29:14.644071
*/

//! What an export says of an account's lists, reviews, comments and people.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::TitleName;
use crate::{Result, Work};

/// A list of titles.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedList {
    /// Its number, which its titles name it by.
    pub id: i32,
    /// Its name.
    pub name: String,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was last renamed.
    pub updated_at: DateTime<Utc>,
}

/// A title of a list.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedListItem {
    /// The list.
    pub list_id: i32,
    /// The title.
    #[sqlx(flatten)]
    pub title: TitleName,
}

/// A review.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedReview {
    /// Of what.
    #[sqlx(flatten)]
    pub title: TitleName,
    /// What it says.
    pub text: String,
    /// Its grade.
    pub rating: i32,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// When it was last edited.
    pub updated_at: DateTime<Utc>,
}

/// A comment, with what its thread is about.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedComment {
    /// Its number, which its answers name it by.
    pub id: i32,
    /// The comment it answers.
    pub parent_id: Option<i32>,
    /// What it says.
    pub text: String,
    /// The title its thread is about.
    #[sqlx(flatten)]
    pub title: TitleName,
    /// The season.
    pub season: Option<i32>,
    /// The episode.
    pub episode: Option<i32>,
    /// When it was written.
    pub created_at: DateTime<Utc>,
}

macro_rules! title_name {
    () => {
        "titles.media_type::text AS kind, titles.tmdb_id, titles.tvdb_id, titles.openlibrary_work_id AS work_id,
        titles.title, titles.year"
    };
}
pub(super) use title_name;

impl Work {
    /// An account's lists, the oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn exported_lists(&mut self, user: i32) -> Result<Vec<ExportedList>> {
        let list = "SELECT id, name, created_at, updated_at FROM lists WHERE user_id = $1
            ORDER BY created_at, id";
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The titles of all an account's lists, each list's in its order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_list_items(&mut self, user: i32) -> Result<Vec<ExportedListItem>> {
        let list = concat!(
            "SELECT list_id, ",
            title_name!(),
            " FROM list_items JOIN lists ON lists.id = list_id JOIN titles ON titles.id = title_id
            WHERE lists.user_id = $1 ORDER BY list_id, position, list_items.id"
        );
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// An account's reviews, the oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_reviews(&mut self, user: i32) -> Result<Vec<ExportedReview>> {
        let list = concat!(
            "SELECT ",
            title_name!(),
            ", text, rating, reviews.created_at, reviews.updated_at
            FROM reviews JOIN titles ON titles.id = title_id
            WHERE user_id = $1 ORDER BY reviews.created_at, reviews.id"
        );
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// An account's comments, the oldest first. An answer has the title of the comment its thread
    /// starts with.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_comments(&mut self, user: i32) -> Result<Vec<ExportedComment>> {
        let list = concat!(
            "WITH RECURSIVE above AS (
                SELECT id AS origin, parent_id, title_id, season, episode FROM comments
                    WHERE user_id = $1
                UNION ALL
                SELECT origin, parent.parent_id, parent.title_id, parent.season, parent.episode
                    FROM above JOIN comments AS parent ON parent.id = above.parent_id
                    WHERE above.title_id IS NULL
            )
            SELECT comments.id, comments.parent_id, comments.text, ",
            title_name!(),
            ", above.season, above.episode, comments.created_at
            FROM above JOIN comments ON comments.id = origin
                JOIN titles ON titles.id = above.title_id
            ORDER BY comments.created_at, comments.id"
        );
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The names of the accounts an account follows.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn names_followed_by(&mut self, user: i32) -> Result<Vec<String>> {
        let list = "SELECT username FROM users JOIN follows ON followed_id = users.id
            WHERE follower_id = $1 ORDER BY follows.id";
        let list = sqlx::query_scalar(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The names of the accounts that follow it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn names_following(&mut self, user: i32) -> Result<Vec<String>> {
        let list = "SELECT username FROM users JOIN follows ON follower_id = users.id
            WHERE followed_id = $1 ORDER BY follows.id";
        let list = sqlx::query_scalar(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The names of the accounts it blocks, each with when that was.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn names_blocked_by(&mut self, user: i32) -> Result<Vec<(String, DateTime<Utc>)>> {
        let list = "SELECT username, user_blocks.created_at FROM users
            JOIN user_blocks ON blocked_id = users.id
            WHERE blocker_id = $1 ORDER BY user_blocks.created_at, user_blocks.id";
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:34.013649
+ Revised: 	2026/12/25 17:13:15.706831
*/

//! Reviews: one for each account and title, by the accounts on the reviewers' list.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::Reactions;
use crate::{Result, Work};

/// A review as one reader sees it.
#[derive(Debug, Clone, FromRow)]
pub struct ReviewRow {
    /// Its number.
    pub id: i32,
    /// The title it is of.
    pub title_id: i32,
    /// Who wrote it.
    pub user_id: i32,
    /// What it says.
    pub text: String,
    /// The grade, 1 to 100.
    pub rating: i32,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// When it was last changed.
    pub updated_at: DateTime<Utc>,
    /// The reactions to it.
    #[sqlx(flatten)]
    pub reactions: Reactions,
    /// Whether the reader reported it.
    pub reported_by_me: bool,
}

/// What a reviewer writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewText {
    /// What it says.
    pub text: String,
    /// The grade.
    pub rating: i32,
}

/// The reviews as the reader bound as `$1` sees them, up to their conditions.
macro_rules! select_reviews {
    () => {
        concat!(
            "SELECT reviews.id, reviews.title_id, reviews.user_id, reviews.text, reviews.rating,
                reviews.created_at, reviews.updated_at, ",
            reaction_columns!("review_likes", "review_id", "reviews.id"),
            ", EXISTS (SELECT FROM review_reports
                WHERE review_id = reviews.id AND reporter_id = $1) AS reported_by_me
            FROM reviews WHERE "
        )
    };
}

impl Work {
    /// The reviews of a title that `reader` sees, the newest first. There are at most as many as
    /// there are reviewers, so they aren't paged.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn reviews_of(&mut self, reader: i32, title: i32) -> Result<Vec<ReviewRow>> {
        let list = concat!(
            select_reviews!(),
            "reviews.title_id = $2 AND ",
            shown_to_reader!("reviews.user_id"),
            " ORDER BY reviews.created_at DESC"
        );
        let list = sqlx::query_as(list).bind(reader).bind(title);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// One review as `reader` sees it, whoever wrote it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn review(&mut self, reader: i32, id: i32) -> Result<Option<ReviewRow>> {
        let find = concat!(select_reviews!(), "reviews.id = $2");
        let find = sqlx::query_as(find).bind(reader).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Who wrote a review.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits no review.
    pub async fn review_author(&mut self, id: i64) -> Result<Option<i32>> {
        let find = "SELECT user_id FROM reviews WHERE id = $1::bigint::integer";
        let find = sqlx::query_scalar(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Whether an account is on the reviewers' list.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn may_review(&mut self, user: i32) -> Result<bool> {
        let find = "SELECT EXISTS (SELECT FROM review_whitelist WHERE user_id = $1)";
        let find = sqlx::query_scalar(find).bind(user);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    /// Writes a review. None when the account reviewed the title already.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_review(
        &mut self,
        (user, title): (i32, i32),
        written: &ReviewText,
    ) -> Result<Option<i32>> {
        let add = "INSERT INTO reviews (user_id, title_id, text, rating, created_at, updated_at)
            SELECT $1, $2, $3, $4, $5::timestamptz, $6::timestamptz WHERE NOT EXISTS
                (SELECT FROM reviews WHERE user_id = $1 AND title_id = $2)
            ON CONFLICT ON CONSTRAINT uq_review_user_title DO NOTHING RETURNING id";
        let add = sqlx::query_scalar(add).bind(user).bind(title);
        let add = add.bind(&written.text).bind(written.rating);
        let add = add.bind(Utc::now()).bind(Utc::now());
        Ok(add.fetch_optional(&mut *self.0).await?)
    }

    /// Rewrites a review. One that says the same keeps its date of change.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn edit_review(&mut self, id: i64, written: &ReviewText) -> Result<()> {
        let edit = "UPDATE reviews SET text = $2, rating = $3, updated_at = $4
            WHERE id = $1::bigint::integer AND (text <> $2 OR rating <> $3)";
        let edit = sqlx::query(edit).bind(id).bind(&written.text);
        let edit = edit.bind(written.rating).bind(Utc::now());
        edit.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Deletes a review with its reactions and reports.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_review(&mut self, id: i64) -> Result<()> {
        // Held first, so no reaction arrives between its removal and the review's.
        let statements = [
            "SELECT id FROM reviews WHERE id = $1::bigint::integer FOR UPDATE",
            "DELETE FROM review_likes WHERE review_id = $1::bigint::integer",
            "DELETE FROM review_reports WHERE review_id = $1::bigint::integer",
            "DELETE FROM reviews WHERE id = $1::bigint::integer",
        ];
        for statement in statements {
            let run = sqlx::query(statement).bind(id);
            run.execute(&mut *self.0).await?;
        }
        Ok(())
    }
}

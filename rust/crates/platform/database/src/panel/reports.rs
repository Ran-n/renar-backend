/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:16.400907
+ Revised: 	2026/12/28 08:29:13.689156
*/

//! What was reported, and what a decision on it changes.
//!
//! A decision holds what it is about first: a report sent meanwhile waits, and then finds it
//! gone, so none is ever cleared unanswered. Only the reports whose senders are told are cleared.

use sqlx::FromRow;

use super::Person;
use crate::{Result, Work};

/// What a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reported {
    /// A comment.
    Comment,
    /// A review.
    Review,
    /// Somebody's profile.
    Profile,
}

/// A comment or a review, held until the transaction ends.
#[derive(Debug, Clone, FromRow)]
pub struct Held {
    /// Its id.
    pub id: i32,
    /// Who wrote it. A deleted account's placeholder has nobody.
    pub user_id: Option<i32>,
    /// The comment it answers.
    pub parent_id: Option<i32>,
    /// What it says.
    pub text: String,
}

impl Work {
    /// Those who reported something, by the age of their accounts.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn reporters_of(&mut self, what: Reported, id: i32) -> Result<Vec<Person>> {
        let find = match what {
            Reported::Comment => {
                "SELECT id, username, email, language, banned FROM users
                    WHERE id IN (SELECT user_id FROM comment_reports WHERE comment_id = $1)
                    ORDER BY id"
            }
            Reported::Review => {
                "SELECT id, username, email, language, banned FROM users
                    WHERE id IN (SELECT reporter_id FROM review_reports WHERE review_id = $1)
                    ORDER BY id"
            }
            Reported::Profile => {
                "SELECT id, username, email, language, banned FROM users
                    WHERE id IN (SELECT reporter_id FROM user_reports WHERE reported_user_id = $1)
                    ORDER BY id"
            }
        };
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// Clears the reports on something that these accounts sent.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn clear_reports(
        &mut self,
        (what, id): (Reported, i32),
        told: &[Person],
    ) -> Result<()> {
        let clear = match what {
            Reported::Comment => {
                "DELETE FROM comment_reports WHERE comment_id = $1 AND user_id = ANY($2)"
            }
            Reported::Review => {
                "DELETE FROM review_reports WHERE review_id = $1 AND reporter_id = ANY($2)"
            }
            Reported::Profile => {
                "DELETE FROM user_reports WHERE reported_user_id = $1 AND reporter_id = ANY($2)"
            }
        };
        let told: Vec<i32> = told.iter().map(|person| person.id).collect();
        let clear = sqlx::query(clear).bind(id).bind(told);
        clear.execute(&mut *self.0).await?;
        Ok(())
    }

    /// An account, without holding it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn person(&mut self, id: i64) -> Result<Option<Person>> {
        let find = "SELECT id, username, email, language, banned FROM users
            WHERE id = $1::bigint::integer";
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// A comment, held.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_comment(&mut self, id: i64) -> Result<Option<Held>> {
        let hold = "SELECT id, user_id, parent_id, text FROM comments
            WHERE id = $1::bigint::integer FOR UPDATE";
        let hold = sqlx::query_as(hold).bind(id);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// Every reply beneath a comment that is held with them ([`Work::hold_branches`]), the nearest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_replies(&mut self, id: i32) -> Result<Vec<Held>> {
        let hold = "SELECT id, user_id, parent_id, text FROM comments WHERE parent_id = ANY($1)
            ORDER BY id FOR UPDATE";
        let (mut replies, mut level) = (Vec::new(), vec![id]);
        // Level by level: once one is held nothing more can answer it.
        while !level.is_empty() {
            let found = sqlx::query_as::<_, Held>(hold).bind(&level);
            let found = found.fetch_all(&mut *self.0).await?;
            level = found.iter().map(|reply| reply.id).collect();
            replies.extend(found);
        }
        Ok(replies)
    }

    /// A review, held.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_review(&mut self, id: i64) -> Result<Option<Held>> {
        let hold = "SELECT id, user_id, NULL::integer AS parent_id, text FROM reviews
            WHERE id = $1::bigint::integer FOR UPDATE";
        let hold = sqlx::query_as(hold).bind(id);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// Deletes a review with what others made of it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn remove_review(&mut self, id: i32) -> Result<()> {
        for statement in [
            "DELETE FROM review_likes WHERE review_id = $1",
            "DELETE FROM review_reports WHERE review_id = $1",
            "DELETE FROM reviews WHERE id = $1",
        ] {
            sqlx::query(statement)
                .bind(id)
                .execute(&mut *self.0)
                .await?;
        }
        Ok(())
    }
}

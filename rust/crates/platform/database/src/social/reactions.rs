/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:33.547317
+ Revised: 	2026/12/25 17:08:55.078793
*/

//! Likes and dislikes. One row for each account and thing: reacting the other way turns it over.

use crate::{Result, Work};

/// What can be reacted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reactable {
    /// A comment.
    Comment,
    /// A review.
    Review,
}

struct Statements {
    find: &'static str,
    turn: &'static str,
    add: &'static str,
    remove: &'static str,
}

impl Reactable {
    const fn statements(self) -> Statements {
        match self {
            Self::Comment => Statements {
                find: "SELECT value FROM comment_likes WHERE comment_id = $1::bigint::integer
                    AND user_id = $2",
                turn: "UPDATE comment_likes SET value = $3 WHERE comment_id = $1::bigint::integer
                    AND user_id = $2",
                add: "INSERT INTO comment_likes (comment_id, user_id, value)
                    VALUES ($1::bigint::integer, $2, $3)
                    ON CONFLICT ON CONSTRAINT uq_comment_like DO NOTHING",
                remove: "DELETE FROM comment_likes WHERE comment_id = $1::bigint::integer
                    AND user_id = $2 AND value = $3",
            },
            Self::Review => Statements {
                find: "SELECT value FROM review_likes WHERE review_id = $1::bigint::integer
                    AND user_id = $2",
                turn: "UPDATE review_likes SET value = $3 WHERE review_id = $1::bigint::integer
                    AND user_id = $2",
                add: "INSERT INTO review_likes (review_id, user_id, value)
                    VALUES ($1::bigint::integer, $2, $3)
                    ON CONFLICT ON CONSTRAINT uq_review_like DO NOTHING",
                remove: "DELETE FROM review_likes WHERE review_id = $1::bigint::integer
                    AND user_id = $2 AND value = $3",
            },
        }
    }
}

impl Work {
    /// Sets how `user` reacts to something, `1` or `-1`. Whether that changed anything.
    ///
    /// # Errors
    ///
    /// When the database fails, or what is reacted to was deleted.
    pub async fn react(
        &mut self,
        what: Reactable,
        (id, user): (i64, i32),
        value: i32,
    ) -> Result<bool> {
        let statements = what.statements();
        let find = sqlx::query_scalar(statements.find).bind(id).bind(user);
        let before: Option<i32> = find.fetch_optional(&mut *self.0).await?;
        if before == Some(value) {
            return Ok(false);
        }
        if before.is_some() {
            let turn = sqlx::query(statements.turn).bind(id).bind(user);
            let turned = turn.bind(value).execute(&mut *self.0).await?;
            if turned.rows_affected() > 0 {
                return Ok(true);
            }
        }
        let add = sqlx::query(statements.add).bind(id).bind(user);
        let added = add.bind(value).execute(&mut *self.0).await?;
        Ok(added.rows_affected() > 0)
    }

    /// Takes back a reaction, only if it is the one named: taking a like back leaves a dislike.
    /// Whether there was one.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits nothing.
    pub async fn take_reaction_back(
        &mut self,
        what: Reactable,
        (id, user): (i64, i32),
        value: i32,
    ) -> Result<bool> {
        let remove = sqlx::query(what.statements().remove).bind(id).bind(user);
        let removed = remove.bind(value).execute(&mut *self.0).await?;
        Ok(removed.rows_affected() > 0)
    }
}

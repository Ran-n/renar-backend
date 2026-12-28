/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:32.135539
+ Revised: 	2026/12/28 04:41:27.947888
*/

//! Writing and deleting comments.

use chrono::Utc;
use sqlx::FromRow;

use crate::{Result, Work};

/// Where a comment goes: at the start of a thread, or beneath another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadRoot {
    /// It starts a thread of a title, or of one of its episodes.
    Starts {
        /// The title.
        title_id: i32,
        /// The season and the episode.
        episode: Option<(i32, i32)>,
    },
    /// It answers a comment, whose thread it is in.
    Answers(i64),
}

/// A comment to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewComment<'a> {
    /// Who writes it.
    pub user_id: i32,
    /// Where it goes.
    pub place: ThreadRoot,
    /// What it says.
    pub text: &'a str,
}

/// A comment that is held, and where it hangs.
#[derive(Debug, Clone, Copy, FromRow)]
pub(crate) struct HeldComment {
    pub(crate) id: i32,
    pub(crate) parent_id: Option<i32>,
    /// None for a placeholder.
    pub(crate) user_id: Option<i32>,
}

impl Work {
    /// Writes a comment.
    ///
    /// # Errors
    ///
    /// When the database fails, or what it answers was deleted; so do all of this file.
    pub async fn add_comment(&mut self, new: &NewComment<'_>) -> Result<i32> {
        let (title, episode, parent) = match new.place {
            ThreadRoot::Starts { title_id, episode } => (Some(title_id), episode, None),
            ThreadRoot::Answers(parent) => (None, None, Some(parent)),
        };
        let (season, episode) = episode.unzip();
        let add = "INSERT INTO comments
                (user_id, title_id, parent_id, season, episode, text, created_at)
            VALUES ($1, $2, $3::bigint::integer, $4, $5, $6, $7) RETURNING id";
        let add = sqlx::query_scalar(add).bind(new.user_id).bind(title);
        let add = add.bind(parent).bind(season).bind(episode);
        let add = add.bind(new.text).bind(Utc::now());
        Ok(add.fetch_one(&mut *self.0).await?)
    }

    /// Who wrote a comment and what it answers. None when there is no such comment.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits no comment.
    pub async fn comment_author(&mut self, id: i64) -> Result<Option<(Option<i32>, Option<i32>)>> {
        let find = "SELECT user_id, parent_id FROM comments WHERE id = $1::bigint::integer";
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Holds comments and every reply beneath them, by number, for whoever deletes them.
    pub(crate) async fn hold_threads(&mut self, roots: &[i64]) -> Result<Vec<HeldComment>> {
        let beneath = "WITH RECURSIVE thread AS (
                SELECT id FROM comments WHERE id = ANY($1::bigint[]::integer[])
                UNION
                SELECT reply.id FROM comments AS reply JOIN thread ON reply.parent_id = thread.id
            )
            SELECT id, parent_id, user_id FROM comments WHERE id IN (SELECT id FROM thread)
            ORDER BY id FOR UPDATE";
        // Asked until nothing new comes: a reply written while the others were being held is
        // only seen by the next look, and once a comment is held nothing more can answer it.
        let mut held = Vec::new();
        loop {
            let look = sqlx::query_as(beneath).bind(roots);
            let found: Vec<HeldComment> = look.fetch_all(&mut *self.0).await?;
            if found.len() == held.len() {
                return Ok(held);
            }
            held = found;
        }
    }

    /// Deletes a comment with every reply beneath it, their reactions and reports.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_comment(&mut self, id: i64) -> Result<()> {
        let held = self.hold_threads(&[id]).await?;
        let held: Vec<i32> = held.iter().map(|comment| comment.id).collect();
        let statements = [
            "DELETE FROM comment_likes WHERE comment_id = ANY($1)",
            "DELETE FROM comment_reports WHERE comment_id = ANY($1)",
            "DELETE FROM comments WHERE id = ANY($1)",
        ];
        for statement in statements {
            let run = sqlx::query(statement).bind(&held);
            run.execute(&mut *self.0).await?;
        }
        Ok(())
    }

    /// Deletes this comment if it is a placeholder that nothing hangs from any more, and then
    /// those above it that this leaves empty.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn prune_placeholders(&mut self, from: Option<i32>) -> Result<()> {
        let mut waiting = from;
        while let Some(id) = waiting {
            // Held before the replies are looked for: of two replies deleted at once, the second
            // waits here and then sees the first one gone.
            let hold = "SELECT parent_id FROM comments WHERE id = $1 AND user_id IS NULL
                FOR UPDATE";
            let hold = sqlx::query_scalar(hold).bind(id);
            let Some(above): Option<Option<i32>> = hold.fetch_optional(&mut *self.0).await? else {
                return Ok(());
            };
            let remove = "DELETE FROM comments WHERE id = $1
                AND NOT EXISTS (SELECT FROM comments WHERE parent_id = $1)";
            let remove = sqlx::query(remove).bind(id);
            let removed = remove.execute(&mut *self.0).await?;
            waiting = above.filter(|_| removed.rows_affected() > 0);
        }
        Ok(())
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.664662
+ Revised: 	2026/12/28 13:19:18.142412
*/

//! Comments as a file has them.

use chrono::{DateTime, Utc};

use crate::social::ThreadRoot;
use crate::{Result, Work};

/// A comment out of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoredComment<'a> {
    /// Who wrote it.
    pub user_id: i32,
    /// Where it goes.
    pub place: ThreadRoot,
    /// What it says.
    pub text: &'a str,
    /// When it was written.
    pub at: DateTime<Utc>,
}

/// The title, the season, the episode and the comment it answers.
type Place = (Option<i32>, Option<i32>, Option<i32>, Option<i64>);

const fn columns(place: ThreadRoot) -> Place {
    match place {
        ThreadRoot::Answers(parent) => (None, None, None, Some(parent)),
        ThreadRoot::Starts {
            title_id,
            episode: Some((season, episode)),
        } => (Some(title_id), Some(season), Some(episode), None),
        ThreadRoot::Starts {
            title_id,
            episode: None,
        } => (Some(title_id), None, None, None),
    }
}

impl Work {
    /// Holds the comments that are about to be answered, by number, as whoever deletes any takes them.
    /// Gives those that are still there.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn hold_answered(&mut self, comments: &[i32]) -> Result<Vec<i32>> {
        let hold = "SELECT id FROM comments WHERE id = ANY($1) ORDER BY id FOR KEY SHARE";
        let hold = sqlx::query_scalar(hold).bind(comments);
        Ok(hold.fetch_all(&mut *self.0).await?)
    }

    /// Writes a comment of a file down, unless its author has the same text there already. Gives
    /// its number and whether it is new.
    ///
    /// # Errors
    ///
    /// When the database fails, or what it is about or answers is gone.
    pub async fn restore_comment(&mut self, comment: &RestoredComment<'_>) -> Result<(i32, bool)> {
        let (title, season, episode, parent) = columns(comment.place);
        let find = "SELECT id FROM comments WHERE user_id = $1 AND text = $2
                AND title_id IS NOT DISTINCT FROM $3 AND season IS NOT DISTINCT FROM $4
                AND episode IS NOT DISTINCT FROM $5
                AND parent_id IS NOT DISTINCT FROM $6::bigint::integer
            ORDER BY id LIMIT 1";
        let find = sqlx::query_scalar(find).bind(comment.user_id);
        let find = find.bind(comment.text).bind(title).bind(season);
        let find = find.bind(episode).bind(parent);
        if let Some(known) = find.fetch_optional(&mut *self.0).await? {
            return Ok((known, false));
        }
        let add = "INSERT INTO comments
                (user_id, text, title_id, season, episode, parent_id, created_at)
            VALUES ($1, $2, $3, $4, $5, $6::bigint::integer, $7) RETURNING id";
        let add = sqlx::query_scalar(add).bind(comment.user_id);
        let add = add.bind(comment.text).bind(title).bind(season);
        let add = add.bind(episode).bind(parent).bind(comment.at);
        Ok((add.fetch_one(&mut *self.0).await?, true))
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:32.290506
+ Revised: 	2026/12/29 19:45:26.791285
*/

//! Reading the threads of comments.

use chrono::{DateTime, Utc};
use renar_model_library::Status;
use sqlx::FromRow;

use super::{Reactions, Slice};
use crate::library::is_unaired;
use crate::{Result, Work};

/// Which thread: the title, and for one episode's its season and number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadKey {
    /// The title.
    pub title_id: i32,
    /// The season and the episode, if the thread is one episode's.
    pub episode: Option<(i32, i32)>,
}

/// The order of the comments that start a thread. Replies always read oldest first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    /// The newest first.
    #[default]
    Newest,
    /// As they were written.
    Oldest,
}

/// A comment as one reader sees it.
#[derive(Debug, Clone, FromRow)]
pub struct CommentRow {
    /// Its number.
    pub id: i32,
    /// Who wrote it; none for a placeholder.
    pub user_id: Option<i32>,
    /// The comment it answers.
    pub parent_id: Option<i32>,
    /// What it says.
    pub text: String,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// The reactions to it.
    #[sqlx(flatten)]
    pub reactions: Reactions,
    /// Whether the reader reported it.
    pub reported_by_me: bool,
}

/// What a commenter's library says of the thread's title or episode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRow)]
pub struct Facts {
    /// Who.
    pub user_id: i32,
    /// Whether they watched it, as anyone may know it.
    pub seen: bool,
    /// Their grade.
    pub rating: Option<i32>,
}

/// An entry of a commenter's of the thread's title.
#[derive(FromRow)]
struct Follower {
    id: i32,
    user_id: i32,
    #[sqlx(try_from = "String")]
    status: Status,
    rating: Option<i32>,
}

/// A comment someone wants to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct ParentRow {
    /// Who wrote it.
    pub user_id: Option<i32>,
    /// The title of its thread.
    pub title_id: i32,
    /// The season of its thread.
    pub season: Option<i32>,
    /// The episode of its thread.
    pub episode: Option<i32>,
    /// How many comments stand above it.
    pub depth: i64,
}

/// The comments that start a thread and that the reader bound as `$1` sees, up to their order.
macro_rules! select_roots {
    () => {
        concat!(
            "SELECT id FROM comments WHERE title_id = $2 AND season IS NOT DISTINCT FROM $3
                AND episode IS NOT DISTINCT FROM $4 AND parent_id IS NULL AND ",
            shown_to_reader!("comments.user_id")
        )
    };
}

impl Work {
    /// One page of the comments that start a thread, newest or oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn thread_roots(
        &mut self,
        reader: i32,
        (thread, order): (ThreadKey, Order),
        slice: Slice,
    ) -> Result<Vec<i32>> {
        // The number breaks ties, so the two orders are exact mirrors.
        let list = match order {
            Order::Oldest => concat!(
                select_roots!(),
                " ORDER BY created_at, id LIMIT $5 OFFSET $6"
            ),
            Order::Newest => concat!(
                select_roots!(),
                " ORDER BY created_at DESC, id DESC LIMIT $5 OFFSET $6"
            ),
        };
        let (season, episode) = thread.episode.unzip();
        let list = sqlx::query_scalar(list).bind(reader).bind(thread.title_id);
        let list = list.bind(season).bind(episode);
        let list = list.bind(slice.limit).bind(slice.offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The numbers of these comments and of every reply beneath them, the given ones first and
    /// then the oldest, at most `most` of them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn thread_ids(&mut self, roots: &[i32], most: i64) -> Result<Vec<i32>> {
        let list = "WITH RECURSIVE thread AS (
                SELECT id, created_at FROM comments WHERE id = ANY($1)
                UNION ALL
                SELECT reply.id, reply.created_at FROM comments AS reply
                    JOIN thread ON reply.parent_id = thread.id
            )
            SELECT id FROM thread ORDER BY (id = ANY($1)) DESC, created_at, id LIMIT $2";
        let list = sqlx::query_scalar(list).bind(roots).bind(most);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// These comments as `reader` sees them, the oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn comments(&mut self, reader: i32, ids: &[i32]) -> Result<Vec<CommentRow>> {
        let list = concat!(
            "SELECT comments.id, comments.user_id, comments.parent_id, comments.text,
                comments.created_at, ",
            reaction_columns!("comment_likes", "comment_id", "comments.id"),
            ", EXISTS (SELECT FROM comment_reports
                WHERE comment_id = comments.id AND user_id = $1) AS reported_by_me
            FROM comments WHERE comments.id = ANY($2) ORDER BY comments.created_at, comments.id"
        );
        let list = sqlx::query_as(list).bind(reader).bind(ids);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// What the libraries of these accounts say of a thread's title or episode. One without the
    /// title isn't among them. Of a title it is the public status that says whether it was
    /// watched, never when: that is the owner's own. Of an episode that hasn't aired nobody but its
    /// watcher hears that they saw it, nor their grade.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn thread_facts(
        &mut self,
        (reader, thread): (i32, ThreadKey),
        users: &[i32],
    ) -> Result<Vec<Facts>> {
        let Some((season, episode)) = thread.episode else {
            return self.title_facts((reader, thread.title_id), users).await;
        };
        let list = concat!(
            "SELECT m.user_id, w.id IS NOT NULL AS seen, w.rating FROM media_items AS m
                    LEFT JOIN episode_watches AS w ON w.media_item_id = m.id AND w.season = $4
                        AND w.episode = $5 AND (m.user_id = $3 OR NOT ",
            is_unaired!("$1", "$4", "$5"),
            ") WHERE m.title_id = $1 AND m.user_id = ANY($2)"
        );
        let list = sqlx::query_as(list).bind(thread.title_id);
        let list = list.bind(users).bind(reader).bind(season).bind(episode);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The same of a title.
    async fn title_facts(
        &mut self,
        (reader, title): (i32, i32),
        users: &[i32],
    ) -> Result<Vec<Facts>> {
        let list = "SELECT id, user_id, status::text AS status, rating FROM media_items
            WHERE title_id = $1 AND user_id = ANY($2)";
        let list = sqlx::query_as(list).bind(title).bind(users);
        let mut rows: Vec<Follower> = list.fetch_all(&mut *self.0).await?;
        let others = rows.iter().filter(|row| row.user_id != reader);
        let others: Vec<i32> = others.map(|row| row.id).collect();
        for shown in self.shown_to_others(&others).await? {
            if let Some(row) = rows.iter_mut().find(|row| row.id == shown.id) {
                row.status = shown.status();
            }
        }
        let facts = rows.into_iter().map(|row| Facts {
            user_id: row.user_id,
            seen: matches!(row.status, Status::Watching | Status::Completed),
            rating: row.rating,
        });
        Ok(facts.collect())
    }

    /// The comment a reply answers, held until the reply is committed: a deletion waits for it.
    ///
    /// # Errors
    ///
    /// When the database fails, or the number fits no comment.
    pub async fn reply_parent(&mut self, id: i64) -> Result<Option<ParentRow>> {
        let hold = "SELECT id FROM comments WHERE id = $1::bigint::integer FOR KEY SHARE";
        let hold = sqlx::query_scalar(hold).bind(id);
        let Some(found): Option<i32> = hold.fetch_optional(&mut *self.0).await? else {
            return Ok(None);
        };
        // Only a thread's first comment says which thread it is.
        let find = "WITH RECURSIVE way AS (
                SELECT id, parent_id, user_id, title_id, season, episode, 0::bigint AS depth
                    FROM comments WHERE id = $1
                UNION ALL
                SELECT up.id, up.parent_id, way.user_id, up.title_id, up.season, up.episode,
                    way.depth + 1
                    FROM comments AS up JOIN way ON up.id = way.parent_id
            )
            SELECT user_id, title_id, season, episode, depth FROM way WHERE parent_id IS NULL";
        let find = sqlx::query_as(find).bind(found);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }
}

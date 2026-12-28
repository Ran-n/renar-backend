/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:15.541861
+ Revised: 	2026/12/28 06:30:08.223291
*/

//! The lists that moderators work through: comments, reported reviews, reported profiles and
//! banned addresses.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// The most a list shows.
const MOST: i64 = 500;

/// What the page shows of the comments that a query gives as `shown`, with their `reports`.
macro_rules! told {
    ($shown:literal) => {
        concat!(
            "WITH shown AS (",
            $shown,
            ")
            SELECT s.id, s.user_id, u.username, i.hash AS avatar_hash,
                EXISTS (SELECT FROM admin_accounts a WHERE a.user_id = s.user_id) AS has_role,
                s.text, s.created_at, s.parent_id IS NOT NULL AS is_reply,
                t.title, t.media_type::text, root.season, root.episode,
                (SELECT count(*) FROM comment_likes l JOIN users liker ON liker.id = l.user_id
                    WHERE l.comment_id = s.id AND l.value > 0 AND NOT liker.banned) AS likes,
                s.reports,
                ARRAY(SELECT reason FROM comment_reports p
                    WHERE p.comment_id = s.id AND reason <> ''
                    ORDER BY p.created_at DESC, p.id DESC LIMIT 3) AS reasons
            FROM shown s JOIN users u ON u.id = s.user_id
            LEFT JOIN images i ON i.id = u.avatar_id
            CROSS JOIN LATERAL (
                WITH RECURSIVE above AS (
                    SELECT s.parent_id, s.title_id, s.season, s.episode
                    UNION ALL
                    SELECT c.parent_id, c.title_id, c.season, c.episode
                    FROM comments c JOIN above ON c.id = above.parent_id
                )
                SELECT title_id, season, episode FROM above WHERE parent_id IS NULL
            ) root
            LEFT JOIN titles t ON t.id = root.title_id
            ORDER BY s.reports DESC, s.created_at DESC, s.id DESC"
        )
    };
}

/// Everybody's: the reported ones, and the newest of the others, which an index has in this order. All
/// the comments there are would be too many to sort.
const BY_ANYONE: &str = told!(
    "SELECT * FROM (
        (SELECT c.*, r.reports FROM (SELECT comment_id, count(*) AS reports FROM comment_reports
                GROUP BY comment_id) r JOIN comments c ON c.id = r.comment_id
            WHERE c.user_id IS NOT NULL
            ORDER BY r.reports DESC, c.created_at DESC, c.id DESC LIMIT $1)
        UNION ALL
        (SELECT c.*, 0::bigint FROM comments c WHERE c.user_id IS NOT NULL
                AND NOT EXISTS (SELECT FROM comment_reports WHERE comment_id = c.id)
            ORDER BY c.created_at DESC, c.id DESC LIMIT $1)
    ) AS found ORDER BY reports DESC, created_at DESC, id DESC LIMIT $1"
);
/// One account's.
const BY_ONE: &str = told!(
    "SELECT * FROM (SELECT c.*, (SELECT count(*) FROM comment_reports WHERE comment_id = c.id) AS reports
            FROM comments c WHERE c.user_id = $2) AS theirs
        ORDER BY reports DESC, created_at DESC, id DESC LIMIT $1"
);

/// The list of comments, and how many there are.
#[derive(Debug, Clone)]
pub struct FlaggedComments {
    /// The first of them.
    pub comments: Vec<FlaggedComment>,
    /// How many there are in all.
    pub total: i64,
    /// Whether that was counted from a part of the rows, so that it is only about right.
    pub is_estimate: bool,
}

/// A comment in the list.
#[derive(Debug, Clone, FromRow)]
pub struct FlaggedComment {
    /// Its id.
    pub id: i32,
    /// Who wrote it.
    pub user_id: i32,
    /// Their name.
    pub username: String,
    /// The hash of their picture.
    pub avatar_hash: Option<String>,
    /// Whether they have a role in the panel.
    pub has_role: bool,
    /// What it says.
    pub text: String,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// Whether it answers another.
    pub is_reply: bool,
    /// The title its thread is about.
    pub title: Option<String>,
    /// What that title is.
    pub media_type: Option<String>,
    /// The season its thread is about.
    pub season: Option<i32>,
    /// The episode its thread is about.
    pub episode: Option<i32>,
    /// Who likes it, as the app counts them: no dislikes, and nobody who is suspended.
    pub likes: i64,
    /// Its reports.
    pub reports: i64,
    /// The newest reasons given, at most three.
    pub reasons: Vec<String>,
}

/// A reported review in the list.
#[derive(Debug, Clone, FromRow)]
pub struct FlaggedReview {
    /// Its id.
    pub id: i32,
    /// Who wrote it.
    pub user_id: i32,
    /// Their name.
    pub username: String,
    /// Whether they have a role in the panel.
    pub has_role: bool,
    /// The title it is about.
    pub title: String,
    /// What it says.
    pub text: String,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// Its reports.
    pub reports: i64,
    /// The newest reasons given, at most three.
    pub reasons: Vec<String>,
}

/// A reported profile in the list.
#[derive(Debug, Clone, FromRow)]
pub struct FlaggedProfile {
    /// The account's id.
    pub id: i32,
    /// Its name.
    pub username: String,
    /// Whether it has a role in the panel.
    pub has_role: bool,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// Its reports.
    pub reports: i64,
    /// The newest reasons given, at most three.
    pub reasons: Vec<String>,
}

/// The addresses banned for good.
#[derive(Debug, Clone)]
pub struct BannedAddresses {
    /// The newest of them.
    pub newest: Vec<BannedAddress>,
    /// Whether there are no others.
    pub are_all: bool,
}

/// An address banned for good.
#[derive(Debug, Clone, FromRow)]
pub struct BannedAddress {
    /// The ban's id.
    pub id: i32,
    /// The address.
    pub ip: String,
    /// Why.
    pub reason: String,
    /// Since when.
    pub created_at: DateTime<Utc>,
}

impl Work {
    /// The comments, the most reported first and then the newest, with how many there are in all;
    /// those of one author where one is given. A reported one is never left out for being old.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn flagged_comments(&mut self, author: Option<i32>) -> Result<FlaggedComments> {
        let (total, is_estimate) = self.count_comments(author).await?;
        let list = match author {
            Some(author) => sqlx::query_as(BY_ONE).bind(MOST).bind(author),
            None => sqlx::query_as(BY_ANYONE).bind(MOST),
        };
        Ok(FlaggedComments {
            comments: list.fetch_all(&mut *self.0).await?,
            total,
            is_estimate,
        })
    }

    /// How many there are, and whether that is only about right: everybody's are counted from a part
    /// of a large table.
    async fn count_comments(&mut self, author: Option<i32>) -> Result<(i64, bool)> {
        if let Some(author) = author {
            let count = "SELECT count(*) FROM comments WHERE user_id = $1";
            let count = sqlx::query_scalar(count).bind(author);
            return Ok((count.fetch_one(&mut *self.0).await?, false));
        }
        let shares = self.shares(&["comments"]).await?;
        let count = "SELECT (count(user_id) * 100 / $1)::bigint
            FROM comments TABLESAMPLE SYSTEM ($1)";
        let count = sqlx::query_scalar(count).bind(shares.of(0));
        Ok((count.fetch_one(&mut *self.0).await?, shares.is_partial()))
    }

    /// The reported reviews, the most reported first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn flagged_reviews(&mut self) -> Result<Vec<FlaggedReview>> {
        let list = "SELECT v.id, v.user_id, u.username, t.title, v.text, v.created_at, r.reports,
                EXISTS (SELECT FROM admin_accounts a WHERE a.user_id = v.user_id) AS has_role,
                ARRAY(SELECT reason FROM review_reports p
                    WHERE p.review_id = v.id AND reason <> ''
                    ORDER BY p.created_at DESC, p.id DESC LIMIT 3) AS reasons
            FROM (SELECT review_id, count(*) AS reports FROM review_reports GROUP BY review_id
                ORDER BY count(*) DESC, review_id DESC LIMIT $1) r
            JOIN reviews v ON v.id = r.review_id JOIN users u ON u.id = v.user_id
            JOIN titles t ON t.id = v.title_id ORDER BY r.reports DESC, v.id DESC";
        let list = sqlx::query_as(list).bind(MOST);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The reported profiles, the most reported first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn flagged_profiles(&mut self) -> Result<Vec<FlaggedProfile>> {
        let list = "SELECT u.id, u.username, u.created_at, r.reports,
                EXISTS (SELECT FROM admin_accounts a WHERE a.user_id = u.id) AS has_role,
                ARRAY(SELECT reason FROM user_reports p
                    WHERE p.reported_user_id = u.id AND reason <> ''
                    ORDER BY p.created_at DESC, p.id DESC LIMIT 3) AS reasons
            FROM (SELECT reported_user_id, count(*) AS reports FROM user_reports
                GROUP BY reported_user_id
                ORDER BY count(*) DESC, reported_user_id DESC LIMIT $1) r
            JOIN users u ON u.id = r.reported_user_id ORDER BY r.reports DESC, u.id DESC";
        let list = sqlx::query_as(list).bind(MOST);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The addresses banned for good, the newest first. An older one than are listed is found by
    /// [`Work::unban_address`].
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn banned_addresses(&mut self) -> Result<BannedAddresses> {
        // One more than is shown tells whether there are more.
        let list = "SELECT id, ip, reason, created_at FROM banned_ips
            ORDER BY created_at DESC, id LIMIT $1 + 1";
        let list = sqlx::query_as(list).bind(MOST);
        let mut newest: Vec<BannedAddress> = list.fetch_all(&mut *self.0).await?;
        let most = usize::try_from(MOST).unwrap_or(usize::MAX);
        let are_all = newest.len() <= most;
        newest.truncate(most);
        Ok(BannedAddresses { newest, are_all })
    }

    /// One of them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn banned_address(&mut self, id: i64) -> Result<Option<BannedAddress>> {
        let find = "SELECT id, ip, reason, created_at FROM banned_ips
            WHERE id = $1::bigint::integer";
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }
}

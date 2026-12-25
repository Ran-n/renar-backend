/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:15.541861
+ Revised: 	2026/12/25 18:17:15.541861
*/

//! The lists that moderators work through: comments, reported reviews, reported profiles and
//! banned addresses.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// The most a list shows.
const MOST: i64 = 500;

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
    /// The reactions to it.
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
    pub async fn flagged_comments(
        &mut self,
        author: Option<i32>,
    ) -> Result<(Vec<FlaggedComment>, i64)> {
        let count = "SELECT count(*) FROM comments
            WHERE user_id IS NOT NULL AND ($1 IS NULL OR user_id = $1)";
        let count = sqlx::query_scalar(count).bind(author);
        let total = count.fetch_one(&mut *self.0).await?;
        let list = "WITH shown AS (
                SELECT c.*, coalesce(r.reports, 0) AS reports FROM comments c
                LEFT JOIN (SELECT comment_id, count(*) AS reports FROM comment_reports
                    GROUP BY comment_id) r ON r.comment_id = c.id
                WHERE c.user_id IS NOT NULL AND ($1 IS NULL OR c.user_id = $1)
                ORDER BY coalesce(r.reports, 0) DESC, c.created_at DESC, c.id DESC LIMIT $2
            )
            SELECT s.id, s.user_id, u.username, i.hash AS avatar_hash,
                EXISTS (SELECT FROM admin_accounts a WHERE a.user_id = s.user_id) AS has_role,
                s.text, s.created_at, s.parent_id IS NOT NULL AS is_reply,
                t.title, t.media_type::text, root.season, root.episode,
                (SELECT count(*) FROM comment_likes l WHERE l.comment_id = s.id) AS likes,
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
            ORDER BY s.reports DESC, s.created_at DESC, s.id DESC";
        let list = sqlx::query_as(list).bind(author).bind(MOST);
        Ok((list.fetch_all(&mut *self.0).await?, total))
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

    /// The addresses banned for good, the newest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn banned_addresses(&mut self) -> Result<Vec<BannedAddress>> {
        let list = "SELECT id, ip, reason, created_at FROM banned_ips ORDER BY created_at DESC, id";
        Ok(sqlx::query_as(list).fetch_all(&mut *self.0).await?)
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

    /// Lifts an address's ban and forgets its offences: with them, the next one would ban it for
    /// good again at once.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unban_address(&mut self, ip: &str) -> Result<()> {
        for statement in [
            "DELETE FROM banned_ips WHERE ip = $1",
            "DELETE FROM strikes WHERE ip = $1",
        ] {
            sqlx::query(statement)
                .bind(ip)
                .execute(&mut *self.0)
                .await?;
        }
        Ok(())
    }
}

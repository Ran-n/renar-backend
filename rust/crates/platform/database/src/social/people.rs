/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:33.424615
+ Revised: 	2026/12/27 18:04:52.819821
*/

//! Accounts as others see them.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// What is shown of an account beside something it wrote.
#[derive(Debug, Clone, Default, FromRow)]
pub struct Author {
    /// Its number.
    pub id: i32,
    /// Its name.
    pub username: String,
    /// The hash of its picture.
    pub avatar_hash: Option<String>,
    /// The hash of its banner.
    pub background_hash: Option<String>,
    /// Until when it is premium.
    pub premium_until: Option<DateTime<Utc>>,
    /// Whether it is verified.
    pub verified: bool,
    /// Since when it is a tester's.
    pub tester_since: Option<DateTime<Utc>>,
    /// The colour of the ring round its picture.
    pub ring_color: Option<String>,
    /// The colour of its name.
    pub name_color: Option<String>,
    /// Whether it may write reviews.
    pub is_reviewer: bool,
}

/// An account's profile, as one reader sees it.
#[derive(Debug, Clone, FromRow)]
pub struct Profile {
    /// Who it is.
    #[sqlx(flatten)]
    pub author: Author,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// How many follow it, suspended accounts left out.
    pub followers: i64,
    /// How many it follows, the same way.
    pub following: i64,
    /// How many titles are in its library.
    pub items: i64,
    /// The minutes it has watched.
    pub total_watch_minutes: i64,
    /// Whether the reader follows it.
    pub is_following: bool,
    /// Whether the reader reported it.
    pub reported_by_me: bool,
}

/// Whether an account is there for a reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It is.
    Shown,
    /// There is none, or a block stands between them: the reader isn't told which.
    Missing,
    /// It is suspended.
    Suspended,
}

/// The columns of an [`Author`], of the table `users` as `u`.
macro_rules! author_columns {
    () => {
        "u.id, u.username, u.premium_until, u.verified, u.tester_since, u.ring_color, u.name_color,
        (SELECT hash FROM images WHERE id = u.avatar_id) AS avatar_hash,
        (SELECT hash FROM images WHERE id = u.background_id) AS background_hash,
        EXISTS (SELECT FROM review_whitelist WHERE user_id = u.id) AS is_reviewer"
    };
}

/// The profiles of the accounts bound as `$2`, as the reader bound as `$1` sees them. A watched
/// episode counts its own runtime where it is known, else its series's.
macro_rules! select_profiles {
    () => {
        concat!(
            "SELECT ",
            author_columns!(),
            ", u.created_at,
            (SELECT count(*) FROM follows AS f JOIN users AS other ON other.id = f.follower_id
                WHERE f.followed_id = u.id AND NOT other.banned) AS followers,
            (SELECT count(*) FROM follows AS f JOIN users AS other ON other.id = f.followed_id
                WHERE f.follower_id = u.id AND NOT other.banned) AS following,
            (SELECT count(*) FROM media_items WHERE user_id = u.id) AS items,
            (SELECT coalesce(sum(
                    CASE
                        WHEN t.media_type = 'film' AND m.status = 'completed'
                            THEN coalesce(t.runtime_minutes, 110)::bigint
                        WHEN t.media_type = 'tv_show'
                            THEN (CASE
                                    WHEN m.status = 'completed' AND m.episodes_watched = 0
                                        AND t.total_episodes IS NOT NULL THEN t.total_episodes
                                    ELSE m.episodes_watched
                                END)::bigint * coalesce(t.runtime_minutes, 40)
                        ELSE 0
                    END
                    + (SELECT coalesce(sum(e.runtime_minutes - coalesce(t.runtime_minutes, 40)), 0)
                        FROM episode_watches AS w
                        JOIN episodes AS e ON e.title_id = m.title_id AND e.season = w.season
                            AND e.episode_number = w.episode
                        WHERE w.media_item_id = m.id AND e.runtime_minutes IS NOT NULL)
                ), 0)::bigint
                FROM media_items AS m JOIN titles AS t ON t.id = m.title_id
                WHERE m.user_id = u.id) AS total_watch_minutes,
            EXISTS (SELECT FROM follows WHERE follower_id = $1 AND followed_id = u.id)
                AS is_following,
            EXISTS (SELECT FROM user_reports WHERE reporter_id = $1 AND reported_user_id = u.id)
                AS reported_by_me
            FROM users AS u WHERE u.id = ANY($2) ORDER BY array_position($2, u.id)"
        )
    };
}

impl Work {
    /// These accounts, by number.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn writers(&mut self, ids: &[i32]) -> Result<HashMap<i32, Author>> {
        let find = concat!(
            "SELECT ",
            author_columns!(),
            " FROM users AS u WHERE u.id = ANY($1)"
        );
        let find = sqlx::query_as::<_, Author>(find).bind(ids);
        let found = find.fetch_all(&mut *self.0).await?;
        Ok(found.into_iter().map(|one| (one.id, one)).collect())
    }

    /// The profiles of these accounts as `reader` sees them, in the order given. One deleted
    /// since its number was read is left out.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn profiles(&mut self, reader: i32, ids: &[i32]) -> Result<Vec<Profile>> {
        let find = sqlx::query_as(select_profiles!()).bind(reader).bind(ids);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// The accounts whose name holds `text`, the shortest names first, 20 at most. The reader and
    /// those hidden from them are left out.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn search_accounts(&mut self, reader: i32, text: &str) -> Result<Vec<i32>> {
        let literal = text.replace('\\', "\\\\").replace('%', "\\%");
        let pattern = format!("%{}%", literal.replace('_', "\\_"));
        let find = concat!(
            "SELECT id FROM users WHERE username ILIKE $2 ESCAPE '\\' AND id <> $1 AND ",
            shown_to_reader!("users.id"),
            " ORDER BY length(username), username_key, id LIMIT 20"
        );
        // Planned for each text: whether to look for its letters in an index or to go through the
        // shortest names depends on how many names hold it.
        let find = sqlx::query_scalar(find).persistent(false);
        let find = find.bind(reader).bind(pattern);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// Whether an account is there for `reader`.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn standing(&mut self, reader: i32, id: i32) -> Result<Standing> {
        let find = "SELECT banned, EXISTS (SELECT FROM user_blocks
                WHERE (blocker_id = $1 AND blocked_id = $2)
                    OR (blocked_id = $1 AND blocker_id = $2))
            FROM users WHERE id = $2";
        let find = sqlx::query_as(find).bind(reader).bind(id);
        let found: Option<(bool, bool)> = find.fetch_optional(&mut *self.0).await?;
        Ok(match found {
            Some((true, _)) => Standing::Suspended,
            Some((false, false)) => Standing::Shown,
            Some((false, true)) | None => Standing::Missing,
        })
    }

    /// Which of these accounts `reader` doesn't see: blocked either way, or suspended.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hidden_among(&mut self, reader: i32, ids: &[i32]) -> Result<HashSet<i32>> {
        let find = concat!(
            "SELECT other FROM unnest($2::int[]) AS given (other) WHERE NOT (",
            shown_to_reader!("given.other"),
            ")"
        );
        let find = sqlx::query_scalar(find).bind(reader).bind(ids);
        let found: Vec<i32> = find.fetch_all(&mut *self.0).await?;
        Ok(found.into_iter().collect())
    }

    /// Whether one account is hidden from `reader`.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_hidden(&mut self, reader: i32, id: i32) -> Result<bool> {
        Ok(!self.hidden_among(reader, &[id]).await?.is_empty())
    }
}

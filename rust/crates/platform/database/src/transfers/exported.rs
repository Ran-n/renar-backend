/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.767866
+ Revised: 	2026/12/28 08:29:14.543547
*/

//! What an export says of an account itself, of its badges and of what it did.

use chrono::{DateTime, NaiveDate, Utc};
use renar_model_titles::Kind;
use sqlx::FromRow;

use crate::{Result, Work};

/// How an export names a title.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct TitleName {
    /// What it is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its number at the film catalogue.
    pub tmdb_id: Option<i32>,
    /// Its number at `TheTVDB`.
    pub tvdb_id: Option<i32>,
    /// Its id at the book catalogue.
    pub work_id: Option<String>,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
}

/// A picture of an account's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedPicture {
    /// The hash of its file.
    pub hash: String,
    /// Where it was fetched from. None for one its owner uploaded.
    pub source: Option<String>,
}

impl NamedPicture {
    pub(super) fn of(hash: Option<String>, source: Option<String>) -> Option<Self> {
        hash.map(|hash| Self { hash, source })
    }
}

/// What only an export needs to know of an account.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedAccount {
    /// How long everything it watched runs.
    pub total_watch_minutes: i64,
    /// When it accepted the terms.
    pub terms_accepted_at: Option<DateTime<Utc>>,
    /// Where its picture was fetched from.
    pub avatar_source: Option<String>,
    /// Where its banner was.
    pub background_source: Option<String>,
}

/// A badge someone earned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedBadge {
    /// Which.
    pub code: String,
    /// Its tier.
    pub tier: i32,
    /// When it was earned.
    pub earned_at: DateTime<Utc>,
    /// Its place among those shown first.
    pub showcase_position: Option<i32>,
    /// The title it was earned with.
    pub title: Option<TitleName>,
}

#[derive(FromRow)]
struct BadgeRow {
    badge_code: String,
    tier: i32,
    earned_at: DateTime<Utc>,
    showcase_position: Option<i32>,
    kind: Option<String>,
    tmdb_id: Option<i32>,
    tvdb_id: Option<i32>,
    work_id: Option<String>,
    title: Option<String>,
    year: Option<i32>,
}

impl From<BadgeRow> for ExportedBadge {
    fn from(row: BadgeRow) -> Self {
        let kind = row.kind.and_then(|kind| Kind::try_from(kind).ok());
        let title = kind.zip(row.title).map(|(kind, title)| TitleName {
            kind,
            tmdb_id: row.tmdb_id,
            tvdb_id: row.tvdb_id,
            work_id: row.work_id,
            title,
            year: row.year,
        });
        Self {
            code: row.badge_code,
            tier: row.tier,
            earned_at: row.earned_at,
            showcase_position: row.showcase_position,
            title,
        }
    }
}

/// The days in a row someone watched something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct ExportedStreak {
    /// The last of them.
    pub last_day: NaiveDate,
    /// How many until then.
    pub run_days: i32,
    /// The most there ever were.
    pub longest: i32,
}

/// Something of someone else's that was liked or disliked, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Reaction {
    /// The comment or the review.
    pub id: i32,
    /// 1 or -1.
    pub value: i32,
}

/// Something of someone else's that was reported, by its number.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Report {
    /// The comment, the review or the account.
    pub id: i32,
    /// Why.
    pub reason: String,
    /// When.
    pub created_at: DateTime<Utc>,
}

/// Something an account was told.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedNotification {
    /// What about.
    pub kind: String,
    /// Its heading.
    pub title: String,
    /// Its text.
    pub body: String,
    /// Whether it was read.
    pub read: bool,
    /// When.
    pub created_at: DateTime<Utc>,
}

/// How often an account asked for something.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct RequestsOfPath {
    /// `GET`, `POST`…
    pub method: String,
    /// The route's template.
    pub path: String,
    /// How often.
    pub count: i64,
    /// When it last did.
    pub last_at: DateTime<Utc>,
}

/// A statement about one account, whose rows are all wanted.
macro_rules! rows_of_account {
    ($(#[$doc:meta])* $name:ident -> $row:ty, $statement:literal) => {
        $(#[$doc])*
        ///
        /// # Errors
        ///
        /// When the database fails.
        pub async fn $name(&mut self, user: i32) -> Result<Vec<$row>> {
            let list = sqlx::query_as($statement).bind(user);
            Ok(list.fetch_all(&mut *self.0).await?)
        }
    };
}

impl Work {
    /// What only an export needs to know of an account. None when it is gone.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn exported_account(&mut self, user: i32) -> Result<Option<ExportedAccount>> {
        let find = "SELECT total_watch_minutes::bigint AS total_watch_minutes, terms_accepted_at,
                avatar.source_url AS avatar_source, background.source_url AS background_source
            FROM users LEFT JOIN images avatar ON avatar.id = avatar_id
            LEFT JOIN images background ON background.id = background_id WHERE users.id = $1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The badges of an account, in the order it earned them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_badges(&mut self, user: i32) -> Result<Vec<ExportedBadge>> {
        let list = "SELECT badge_code, tier, earned_at, showcase_position,
                titles.media_type::text AS kind, tmdb_id, tvdb_id,
                openlibrary_work_id AS work_id, title, year
            FROM user_badges LEFT JOIN titles ON titles.id = title_id
            WHERE user_id = $1 ORDER BY earned_at, user_badges.id";
        let list = sqlx::query_as(list).bind(user);
        let rows: Vec<BadgeRow> = list.fetch_all(&mut *self.0).await?;
        Ok(rows.into_iter().map(ExportedBadge::from).collect())
    }

    /// The days in a row an account watched something.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_streak(&mut self, user: i32) -> Result<Option<ExportedStreak>> {
        let find = "SELECT last_day, run_days, longest FROM user_streaks WHERE user_id = $1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The moments an account signed in at.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_logins(&mut self, user: i32) -> Result<Vec<DateTime<Utc>>> {
        let list = "SELECT created_at FROM login_events WHERE user_id = $1 ORDER BY created_at, id";
        let list = sqlx::query_scalar(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    rows_of_account! {
        /// What an account thinks of others' comments.
        comment_reactions_of -> Reaction,
        "SELECT comment_id AS id, value FROM comment_likes WHERE user_id = $1
            ORDER BY comment_likes.id"
    }

    rows_of_account! {
        /// What an account thinks of others' reviews.
        review_reactions_of -> Reaction,
        "SELECT review_id AS id, value FROM review_likes WHERE user_id = $1
            ORDER BY review_likes.id"
    }

    rows_of_account! {
        /// The comments an account reported.
        comment_reports_of -> Report,
        "SELECT comment_id AS id, reason, created_at FROM comment_reports WHERE user_id = $1
            ORDER BY comment_reports.id"
    }

    rows_of_account! {
        /// The reviews an account reported.
        review_reports_of -> Report,
        "SELECT review_id AS id, reason, created_at FROM review_reports WHERE reporter_id = $1
            ORDER BY review_reports.id"
    }

    rows_of_account! {
        /// The accounts an account reported.
        account_reports_of -> Report,
        "SELECT reported_user_id AS id, reason, created_at FROM user_reports
            WHERE reporter_id = $1 ORDER BY user_reports.id"
    }

    rows_of_account! {
        /// Everything an account was told.
        exported_notifications -> ExportedNotification,
        "SELECT kind, title, body, read, created_at FROM notifications WHERE user_id = $1
            ORDER BY created_at, id"
    }

    rows_of_account! {
        /// How many requests an account made each day.
        exported_days -> (NaiveDate, i32),
        "SELECT day, count FROM request_days WHERE user_id = $1 ORDER BY day"
    }

    rows_of_account! {
        /// How often an account asked for each thing.
        exported_paths -> RequestsOfPath,
        "SELECT method, path, count, last_at FROM endpoint_stats WHERE user_id = $1
            ORDER BY method, path"
    }
}

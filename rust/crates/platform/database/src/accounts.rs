/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.133759
+ Revised: 	2026/12/29 17:07:26.182257
*/

//! Accounts, as signing in and the current account need them.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::FromRow;

use crate::{Result, Work};

/// An account with what depends on it. Its password hash is in here: never log one whole.
#[derive(Clone, FromRow)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the table's own columns"
)]
pub struct Account {
    /// Its number.
    pub id: i32,
    /// Its name.
    pub username: String,
    /// The form of its name that no two accounts share.
    pub username_key: String,
    /// Its address, or an unconfirmed one.
    pub email: String,
    /// The form of its address that no two accounts share.
    pub email_key: String,
    /// The app's language.
    pub language: String,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// The bcrypt hash of its password.
    pub password_hash: String,
    /// Tokens made before this moment are no longer good.
    pub password_changed_at: Option<DateTime<Utc>>,
    /// Whether it may use the server at all.
    pub banned: bool,
    /// Its last request, to a quarter of an hour.
    pub last_active_at: Option<DateTime<Utc>>,
    /// Until when it is premium.
    pub premium_until: Option<DateTime<Utc>>,
    /// Whether its address was confirmed.
    pub email_confirmed: bool,
    /// The address it is moving to.
    pub pending_email: Option<String>,
    /// Whether the address counts as confirmed without a code.
    pub email_confirmation_bypassed: bool,
    /// When its owner asked for its deletion.
    pub deletion_requested_at: Option<DateTime<Utc>>,
    /// Whether it is verified.
    pub verified: bool,
    /// Whether it asked to be.
    pub verification_requested: bool,
    /// Since when it is a tester's.
    pub tester_since: Option<DateTime<Utc>>,
    /// The colour of the ring round its picture.
    pub ring_color: Option<String>,
    /// The colour of its name.
    pub name_color: Option<String>,
    /// The app's theme.
    pub theme: String,
    /// Whether titles show in their own language.
    pub show_original_titles: bool,
    /// Whether the home screen has its large picture.
    pub home_hero_enabled: bool,
    /// Whether the app opens on the home screen.
    pub home_on_launch: bool,
    /// How the home screen shows progress.
    pub home_progress_style: String,
    /// The colour of a season's progress.
    pub home_season_color: Option<String>,
    /// The colour of a series's progress.
    pub home_series_color: Option<String>,
    /// The colours of the countdowns.
    pub countdown_colors: Option<Value>,
    /// The colours of the statuses.
    pub status_colors: Option<Value>,
    /// How an episode's number is written.
    pub episode_label_style: String,
    /// Whether the welcome was shown.
    pub has_seen_welcome: bool,
    /// Whether episodes that got out before their air date count as out.
    pub shows_leaks: bool,
    /// The row of its picture.
    pub avatar_id: Option<i32>,
    /// The row of its banner.
    pub background_id: Option<i32>,
    /// The hash of its picture.
    pub avatar_hash: Option<String>,
    /// The hash of its banner.
    pub background_hash: Option<String>,
    /// Whether signing in asks for a code.
    pub authenticator_enabled: bool,
    /// Goes up whenever its authenticator changes.
    pub authenticator_version: i32,
    /// Sessions made before this moment are over, but for the kept one.
    pub sessions_since: Option<DateTime<Utc>>,
    /// The hash of the token of the session that its authenticator was turned on with.
    pub kept_session: Option<Vec<u8>>,
    /// Whether it has a role in the panel.
    pub has_role: bool,
    /// Whether it may write reviews.
    pub can_review: bool,
}

impl Account {
    /// Whether it is premium at this moment.
    #[must_use]
    pub fn is_premium(&self, now: DateTime<Utc>) -> bool {
        self.premium_until.is_some_and(|until| until > now)
    }
}

/// The statement that reads one account, by what `$filter` compares with `$1`.
macro_rules! account_where {
    ($filter:literal) => {
        concat!(
            "SELECT users.*, avatar.hash AS avatar_hash, background.hash AS background_hash,
                authenticator.secret_enc IS NOT NULL AS authenticator_enabled,
                coalesce(authenticator.version, 0) AS authenticator_version,
                authenticator.sessions_since, authenticator.kept_session,
                EXISTS (SELECT FROM admin_accounts WHERE user_id = users.id) AS has_role,
                EXISTS (SELECT FROM review_whitelist WHERE user_id = users.id) AS can_review
            FROM users
            LEFT JOIN images avatar ON avatar.id = users.avatar_id
            LEFT JOIN images background ON background.id = users.background_id
            LEFT JOIN user_authenticators authenticator ON authenticator.user_id = users.id
            WHERE ",
            $filter
        )
    };
}

impl Work {
    /// The account with this number.
    ///
    /// # Errors
    ///
    /// When the database fails, as everywhere in this file.
    pub async fn account(&mut self, id: i32) -> Result<Option<Account>> {
        let find = sqlx::query_as(account_where!("users.id = $1")).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The same, held until the transaction ends: whoever else would change it waits. Take it
    /// before a code or an authenticator of the account, as everyone does, so two requests never
    /// wait for each other.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_account(&mut self, id: i32) -> Result<Option<Account>> {
        // Not FOR UPDATE, which would hold up everything that only points at the account.
        let lock = "SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE";
        sqlx::query(lock).bind(id).execute(&mut *self.0).await?;
        // Read apart: the statement that waited still sees the other tables as they were before.
        self.account(id).await
    }

    /// The account whose address has this key.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn account_by_email(&mut self, key: &str) -> Result<Option<Account>> {
        let find = sqlx::query_as(account_where!("users.email_key = $1")).bind(key);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The account whose name has this key.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn account_by_key(&mut self, key: &str) -> Result<Option<Account>> {
        let find = sqlx::query_as(account_where!("users.username_key = $1")).bind(key);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Writes down that an account is in use.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn touch(&mut self, id: i32, now: DateTime<Utc>) -> Result<()> {
        let touch = "UPDATE users SET last_active_at = $2 WHERE id = $1";
        sqlx::query(touch)
            .bind(id)
            .bind(now)
            .execute(&mut *self.0)
            .await?;
        Ok(())
    }

    /// Writes down a finished sign-in, which also calls off a deletion its owner asked for. False,
    /// and nothing is written, when the password isn't the one of `password_hash` any more.
    ///
    /// Its session counts from `now`, which must be read before this: a change of the password
    /// that comes after is stamped once it holds the account, so later than any such session.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn record_login(
        &mut self,
        (id, password_hash): (i32, &str),
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let enter = "UPDATE users SET last_active_at = $2, deletion_requested_at = NULL
            WHERE id = $1 AND password_hash = $3";
        let entered = sqlx::query(enter)
            .bind(id)
            .bind(now)
            .bind(password_hash)
            .execute(&mut *self.0)
            .await?;
        if entered.rows_affected() == 0 {
            return Ok(false);
        }
        let record = "INSERT INTO login_events (user_id, created_at) VALUES ($1, $2)";
        sqlx::query(record)
            .bind(id)
            .bind(now)
            .execute(&mut *self.0)
            .await?;
        Ok(true)
    }

    /// Whether anyone is an admin.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn has_admin(&mut self) -> Result<bool> {
        let any = "SELECT EXISTS (SELECT FROM admin_accounts WHERE role = 'admin')";
        Ok(sqlx::query_scalar(any).fetch_one(&mut *self.0).await?)
    }
}

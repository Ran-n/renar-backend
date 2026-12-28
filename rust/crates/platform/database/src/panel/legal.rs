/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.266839
+ Revised: 	2026/12/28 06:30:08.282958
*/

//! Who was told that the legal texts changed.
//!
//! An account is told once: its row is written together with its notification, and its e-mail is
//! marked only once it went. A run that stops half-way goes on where it was the next time.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use super::Person;
use crate::{Result, Work};

/// An account whose e-mail is due.
#[derive(Debug, Clone, FromRow)]
pub struct UnmailedNotice {
    /// Whom to write to.
    #[sqlx(flatten)]
    pub person: Person,
    /// The day the texts apply to them.
    pub applies_on: NaiveDate,
}

/// How many are still to be told.
#[derive(Debug, Clone, Copy, FromRow)]
pub struct Untold {
    /// The accounts from before the texts that weren't told yet.
    pub accounts: i64,
    /// The e-mails that are due.
    pub mails: i64,
    /// Whether the accounts were counted from a part of them, so that it is only about right.
    pub is_estimate: bool,
}

/// The day the texts are from, as the moment it began.
fn start(of: NaiveDate) -> DateTime<Utc> {
    of.and_time(chrono::NaiveTime::MIN).and_utc()
}

impl Work {
    /// How many accounts from before the texts weren't told yet, and how many e-mails are due. Of very
    /// many accounts a part is read.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn count_untold(&mut self, dated: NaiveDate) -> Result<Untold> {
        let shares = self.shares(&["users"]).await?;
        let count = "SELECT
            (SELECT (count(*) * 100 / $3)::bigint FROM users TABLESAMPLE SYSTEM ($3)
                WHERE created_at < $2 AND NOT EXISTS (
                    SELECT FROM legal_notices WHERE user_id = users.id AND document_date = $1)
            ) AS accounts,
            (SELECT count(*) FROM legal_notices JOIN users ON users.id = user_id
                WHERE document_date = $1 AND emailed_at IS NULL AND email_confirmed) AS mails,
            $4 AS is_estimate";
        let count = sqlx::query_as(count).bind(dated).bind(start(dated));
        let count = count.bind(shares.of(0)).bind(shares.is_partial());
        Ok(count.fetch_one(&mut *self.0).await?)
    }

    /// So many of the accounts after `last` that weren't told yet.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn untold_after(
        &mut self,
        last: i32,
        (dated, most): (NaiveDate, i64),
    ) -> Result<Vec<Person>> {
        let find = "SELECT id, username, email, language, banned FROM users
            WHERE created_at < $2 AND id > $3 AND NOT EXISTS (
                SELECT FROM legal_notices WHERE user_id = users.id AND document_date = $1)
            ORDER BY id LIMIT $4";
        let find = sqlx::query_as(find).bind(dated).bind(start(dated));
        Ok(find.bind(last).bind(most).fetch_all(&mut *self.0).await?)
    }

    /// Writes down that an account is told, in the app too unless it is banned. False when
    /// another run did it first, or the account was deleted since it was read. One that is there is
    /// held against its deletion until the transaction ends.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_legal_notice(
        &mut self,
        person: &Person,
        (dated, applies_on): (NaiveDate, NaiveDate),
    ) -> Result<bool> {
        let note = "INSERT INTO legal_notices
                (user_id, document_date, applies_on, notified_at, created_at)
            SELECT id, $2, $3, $4, $5 FROM users WHERE id = $1 FOR KEY SHARE
            ON CONFLICT DO NOTHING";
        let now = Utc::now();
        let note = sqlx::query(note)
            .bind(person.id)
            .bind(dated)
            .bind(applies_on);
        let note = note.bind((!person.banned).then_some(now)).bind(now);
        Ok(note.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// The first account after `last` whose e-mail is due, its row held: of two runs at once,
    /// one passes over what the other holds.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_unmailed_after(
        &mut self,
        last: i32,
        dated: NaiveDate,
    ) -> Result<Option<UnmailedNotice>> {
        let hold = "SELECT users.id, username, email, language, banned, applies_on
            FROM legal_notices JOIN users ON users.id = user_id
            WHERE document_date = $1 AND emailed_at IS NULL AND email_confirmed AND user_id > $2
            ORDER BY user_id LIMIT 1 FOR UPDATE OF legal_notices SKIP LOCKED";
        let hold = sqlx::query_as(hold).bind(dated).bind(last);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// Writes down that an account's e-mail went.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_legal_mail(&mut self, user_id: i32, dated: NaiveDate) -> Result<()> {
        let note = "UPDATE legal_notices SET emailed_at = now()
            WHERE user_id = $1 AND document_date = $2";
        let note = sqlx::query(note).bind(user_id).bind(dated);
        note.execute(&mut *self.0).await?;
        Ok(())
    }
}

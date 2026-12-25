/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.536688
+ Revised: 	2026/12/25 15:41:06.235065
*/

//! Sessions of the page that shows the Turnstile check: the app opens the page, the page reports
//! the token, and the app asks for it. They are in the database so that a restart ends none.

use chrono::{DateTime, TimeDelta, Utc};

use crate::{Result, Work};

/// A sign-up screen left open longer than this gets a new session.
const LASTS: TimeDelta = TimeDelta::minutes(10);

fn oldest(now: DateTime<Utc>) -> DateTime<Utc> {
    now - LASTS
}

impl Work {
    /// Begins a session, and forgets those that ended.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn begin_widget(&mut self, id: &str) -> Result<()> {
        let now = Utc::now();
        let forget = "DELETE FROM turnstile_widget_sessions WHERE created_at < $1";
        let forget = sqlx::query(forget).bind(oldest(now));
        forget.execute(&mut *self.0).await?;
        let begin = "INSERT INTO turnstile_widget_sessions (id, created_at) VALUES ($1, $2)";
        let begin = sqlx::query(begin).bind(id).bind(now);
        begin.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The token of a session under way: `None` when there is no such session, and `Some(None)`
    /// while its check isn't done.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn widget_token(&mut self, id: &str) -> Result<Option<Option<String>>> {
        let read = "SELECT token FROM turnstile_widget_sessions WHERE id = $1 AND created_at >= $2";
        let read = sqlx::query_scalar(read).bind(id).bind(oldest(Utc::now()));
        Ok(read.fetch_optional(&mut *self.0).await?)
    }

    /// Stores the token of a session; false when it isn't under way.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_widget_token(&mut self, id: &str, token: &str) -> Result<bool> {
        let set = "UPDATE turnstile_widget_sessions SET token = $2
            WHERE id = $1 AND created_at >= $3";
        let set = sqlx::query(set)
            .bind(id)
            .bind(token)
            .bind(oldest(Utc::now()));
        Ok(set.execute(&mut *self.0).await?.rows_affected() == 1)
    }

    /// Ends a session.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn end_widget(&mut self, id: &str) -> Result<()> {
        let end = "DELETE FROM turnstile_widget_sessions WHERE id = $1";
        sqlx::query(end).bind(id).execute(&mut *self.0).await?;
        Ok(())
    }
}

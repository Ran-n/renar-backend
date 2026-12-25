/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.274803
+ Revised: 	2026/12/25 16:38:48.883423
*/

//! What the app tells someone in its list of notifications.

use chrono::Utc;

use crate::{Result, Work};

/// A notification to be made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Notice<'a> {
    /// What it is about, by which the app chooses its picture and where it leads.
    pub kind: &'a str,
    /// Its first line.
    pub title: &'a str,
    /// The rest.
    pub body: &'a str,
    /// The entry it is about.
    pub entry_id: Option<i32>,
    /// The season and the episode it is about.
    pub episode: Option<(i32, i32)>,
}

impl Work {
    /// Adds a notification to someone's list. Tell their open apps once it is committed.
    ///
    /// # Errors
    ///
    /// When the database fails, or they were told of the same episode before
    /// (`uq_notification_event`).
    pub async fn notify(&mut self, user: i32, notice: &Notice<'_>) -> Result<()> {
        let (season, episode) = notice.episode.unzip();
        let add = "INSERT INTO notifications (user_id, media_item_id, kind, title, body, season,
                episode, read, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8)";
        let add = sqlx::query(add)
            .bind(user)
            .bind(notice.entry_id)
            .bind(notice.kind)
            .bind(notice.title)
            .bind(notice.body)
            .bind(season)
            .bind(episode)
            .bind(Utc::now());
        add.execute(&mut *self.0).await?;
        Ok(())
    }
}

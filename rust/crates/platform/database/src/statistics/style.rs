/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:08:59.933270
+ Revised: 	2026/12/25 17:25:00.345801
*/

//! What premium lets an account change about itself.

use serde_json::Value;
use sqlx::FromRow;
use sqlx::types::Json;

use crate::{Result, Work};

/// The colours of an account's profile and of its app. A map is `None` when its column is
/// empty, and JSON's `null` when it was cleared.
#[derive(Debug, Clone, Default, PartialEq, FromRow)]
pub struct Style {
    /// The ring round its picture.
    pub ring_color: Option<String>,
    /// Its name.
    pub name_color: Option<String>,
    /// A season's progress.
    pub home_season_color: Option<String>,
    /// A series's progress.
    pub home_series_color: Option<String>,
    /// The countdowns, by how near.
    pub countdown_colors: Option<Json<Value>>,
    /// The statuses, by name.
    pub status_colors: Option<Json<Value>>,
}

const HELD: &str = "SELECT ring_color, name_color, home_season_color, home_series_color,
        countdown_colors, status_colors
    FROM users WHERE id = $1 FOR NO KEY UPDATE";
const SAVE: &str = "UPDATE users SET ring_color = $2, name_color = $3, home_season_color = $4,
        home_series_color = $5, countdown_colors = $6, status_colors = $7 WHERE id = $1";

impl Work {
    /// An account's colours, its row held until the transaction ends so two changes of one map
    /// don't lose each other's keys.
    ///
    /// # Errors
    ///
    /// When the database fails, or there is no such account; so do all of this file.
    pub async fn hold_style(&mut self, user: i32) -> Result<Style> {
        let hold = sqlx::query_as(HELD).bind(user);
        Ok(hold.fetch_one(&mut *self.0).await?)
    }

    /// Stores an account's colours.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_style(&mut self, user: i32, style: &Style) -> Result<()> {
        let save = sqlx::query(SAVE).bind(user).bind(&style.ring_color);
        let save = save.bind(&style.name_color).bind(&style.home_season_color);
        let save = save.bind(&style.home_series_color);
        let save = save
            .bind(&style.countdown_colors)
            .bind(&style.status_colors);
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes down that an account asks to be verified, or no longer does.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_verification_request(
        &mut self,
        user: i32,
        is_asked: VerificationAsk,
    ) -> Result<()> {
        let set = "UPDATE users SET verification_requested = $2 WHERE id = $1";
        let asked = is_asked == VerificationAsk::Made;
        let set = sqlx::query(set).bind(user).bind(asked);
        set.execute(&mut *self.0).await?;
        Ok(())
    }
}

/// Whether an account asks for the verified mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationAsk {
    /// It does.
    Made,
    /// It doesn't, or not any more.
    Withdrawn,
}

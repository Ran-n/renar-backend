/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:42:53.513010
+ Revised: 	2026/12/25 17:42:53.513010
*/

//! Adding, grading, placing and taking away the times something was watched.

use crate::library::moment::{Moment, Scope, WatchPlace};
use crate::{Result, Work};

impl Work {
    /// Notes that something was watched again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_rewatch(
        &mut self,
        (entry, scope): (i32, Scope),
        moment: &Moment,
    ) -> Result<()> {
        let (season, episode) = scope.numbers();
        let add = "INSERT INTO watch_events (media_item_id, season, episode, watched_at,
                utc_offset_minutes, date_origin, screen, provider_id)
            VALUES ($1, $2, $3, $4, $5, $6::dateorigin, $7::watchscreen, $8)";
        let add = sqlx::query(add)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name())
            .bind(&moment.place.screen)
            .bind(moment.place.provider_id);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Takes one event away.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_event(&mut self, event: i32) -> Result<()> {
        let delete = sqlx::query("DELETE FROM watch_events WHERE id = $1").bind(event);
        delete.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives one event another grade, or none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_event_rating(&mut self, event: i32, rating: Option<i32>) -> Result<()> {
        let set = "UPDATE watch_events SET rating = $2 WHERE id = $1";
        let set = sqlx::query(set).bind(event).bind(rating);
        set.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes where an episode was first watched on its mark.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_episode_place(
        &mut self,
        entry: i32,
        ((season, episode), place): ((i32, i32), &WatchPlace),
    ) -> Result<()> {
        let set = "UPDATE episode_watches SET screen = $4::watchscreen, provider_id = $5
            WHERE media_item_id = $1 AND season = $2 AND episode = $3";
        let set = sqlx::query(set)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(&place.screen)
            .bind(place.provider_id);
        set.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes where one time of watching happened.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_event_place(&mut self, event: i32, place: &WatchPlace) -> Result<()> {
        let set = "UPDATE watch_events SET screen = $2::watchscreen, provider_id = $3
            WHERE id = $1";
        let set = sqlx::query(set)
            .bind(event)
            .bind(&place.screen)
            .bind(place.provider_id);
        set.execute(&mut *self.0).await?;
        Ok(())
    }
}

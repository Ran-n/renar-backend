/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:18.126383
+ Revised: 	2026/12/27 18:04:52.893042
*/

//! What the badges are worked out from, and the awards themselves.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// A watch someone tapped, with when its episode was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Tapped {
    /// The title watched.
    pub title_id: i32,
    /// The season; none for a film or a book.
    pub season: Option<i32>,
    /// The episode; none for a film or a book.
    pub episode: Option<i32>,
    /// When it was tapped.
    pub at: DateTime<Utc>,
    /// The minutes the watcher's clock was ahead of UTC, if known.
    pub offset: Option<i16>,
    /// The day the episode was first shown, if known.
    pub air_date: Option<NaiveDate>,
}

/// A daily streak as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Streak {
    /// The latest day with a tapped watch.
    pub last_day: NaiveDate,
    /// The days in a row up to it.
    pub run_days: i32,
    /// The longest run ever.
    pub longest: i32,
}

/// A tier about to be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewBadge<'a> {
    /// Which badge.
    pub code: &'a str,
    /// The title it is about, if it is about one.
    pub title_id: Option<i32>,
    /// Its tier, or the days of a streak's milestone.
    pub tier: i32,
    /// When it was reached.
    pub earned_at: DateTime<Utc>,
    /// Set for one that needs no card.
    pub seen_at: Option<DateTime<Utc>>,
}

/// The watches an account tapped, oldest first, with more conditions.
macro_rules! tapped {
    ($more:literal) => {
        concat!(
            "SELECT media_items.title_id, watch_events.season, watch_events.episode,
                watched_at AS at, utc_offset_minutes AS offset, episodes.air_date
            FROM watch_events JOIN media_items ON media_items.id = media_item_id
                LEFT JOIN episodes ON episodes.title_id = media_items.title_id
                    AND episodes.season = watch_events.season
                    AND episode_number = watch_events.episode
            WHERE user_id = $1 AND date_origin = 'marked' AND ",
            $more,
            " ORDER BY watched_at, watch_events.id"
        )
    };
}

const LAST_EPISODES: &str = "SELECT DISTINCT ON (title_id) title_id, season, episode_number
    FROM episodes JOIN titles ON titles.id = title_id
    WHERE title_id = ANY($1) AND show_status = ANY($2) AND air_date IS NOT NULL
    ORDER BY title_id, season DESC, episode_number DESC";

const SAVE_STREAK: &str = "INSERT INTO user_streaks (user_id, last_day, run_days, longest)
    VALUES ($1, $2, $3, $4)
    ON CONFLICT (user_id) DO UPDATE SET last_day = excluded.last_day,
        run_days = excluded.run_days, longest = greatest(user_streaks.longest, excluded.longest)";

const ADD: &str = "INSERT INTO user_badges
        (user_id, badge_code, title_id, tier, earned_at, seen_at)
    VALUES ($1, $2, $3, $4, $5, $6)
    ON CONFLICT ON CONSTRAINT uq_user_badge_tier DO NOTHING RETURNING id";

impl Work {
    /// The language of an account whose row is now held until the transaction ends, so two that
    /// change its badges take turns; `None` when it was deleted.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn hold_badge_owner(&mut self, user: i32) -> Result<Option<String>> {
        let hold = "SELECT language FROM users WHERE id = $1 FOR NO KEY UPDATE";
        let hold = sqlx::query_scalar(hold).bind(user);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// The watches an account tapped from `from` to `until`, oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn tapped_watches(
        &mut self,
        user: i32,
        (from, until): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<Vec<Tapped>> {
        let list = sqlx::query_as(tapped!("watched_at BETWEEN $2 AND $3"))
            .bind(user)
            .bind(from)
            .bind(until);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Those of them that are of some titles.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn tapped_of(
        &mut self,
        (user, titles): (i32, &[i32]),
        (from, until): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<Vec<Tapped>> {
        let list = tapped!("watched_at BETWEEN $2 AND $3 AND media_items.title_id = ANY($4)");
        let list = sqlx::query_as(list).bind(user).bind(from).bind(until);
        Ok(list.bind(titles).fetch_all(&mut *self.0).await?)
    }

    /// The watches an account tapped from this event on, whatever their date.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn tapped_since(&mut self, user: i32, event: i32) -> Result<Vec<Tapped>> {
        let list = sqlx::query_as(tapped!("watch_events.id >= $2"));
        Ok(list.bind(user).bind(event).fetch_all(&mut *self.0).await?)
    }

    /// The first watch of an account that is dated after a moment.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn first_tapped_after(
        &mut self,
        user: i32,
        moment: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let find = "SELECT min(watched_at) FROM watch_events
            JOIN media_items ON media_items.id = media_item_id
            WHERE user_id = $1 AND date_origin = 'marked' AND watched_at > $2";
        let find = sqlx::query_scalar(find).bind(user).bind(moment);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    /// The last dated episode of each of these shows that are in one of these states, as title,
    /// season and number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn last_episodes(
        &mut self,
        titles: &[i32],
        states: &[&str],
    ) -> Result<Vec<(i32, i32, i32)>> {
        let list = sqlx::query_as(LAST_EPISODES).bind(titles).bind(states);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// An account's streak, if one was ever stored.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn streak(&mut self, user: i32) -> Result<Option<Streak>> {
        let find = "SELECT last_day, run_days, longest FROM user_streaks WHERE user_id = $1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Stores a streak; the longest never goes down. With none, the present run is over.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_streak(&mut self, user: i32, streak: Option<Streak>) -> Result<()> {
        let Some(streak) = streak else {
            let end = "UPDATE user_streaks SET run_days = 0 WHERE user_id = $1";
            sqlx::query(end).bind(user).execute(&mut *self.0).await?;
            return Ok(());
        };
        let save = sqlx::query(SAVE_STREAK).bind(user).bind(streak.last_day);
        let save = save.bind(streak.run_days).bind(streak.longest);
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The tiers an account has, as code, title and tier.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn held_badges(&mut self, user: i32) -> Result<Vec<(String, Option<i32>, i32)>> {
        let list = "SELECT badge_code, title_id, tier FROM user_badges WHERE user_id = $1";
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Gives a tier. False, with nothing written, when the account has it already.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_badge(&mut self, user: i32, badge: &NewBadge<'_>) -> Result<bool> {
        let add = sqlx::query_scalar(ADD).bind(user).bind(badge.code);
        let add = add.bind(badge.title_id).bind(badge.tier);
        let add = add.bind(badge.earned_at).bind(badge.seen_at);
        let id: Option<i32> = add.fetch_optional(&mut *self.0).await?;
        Ok(id.is_some())
    }

    /// The name of a title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn title_name(&mut self, title: i32) -> Result<Option<String>> {
        let find = "SELECT title FROM titles WHERE id = $1";
        let find = sqlx::query_scalar(find).bind(title);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }
}

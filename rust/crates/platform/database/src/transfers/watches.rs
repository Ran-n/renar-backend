/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.995503
+ Revised: 	2026/12/29 15:33:58.377729
*/

//! Watches as a file has them: each with its own date, grade and place.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::library::Origin;
use crate::{Result, Work};

/// A watch out of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredWatch {
    /// The season and the episode; none for a whole title.
    pub episode: Option<(i32, i32)>,
    /// When.
    pub at: DateTime<Utc>,
    /// The grade it got.
    pub rating: Option<i32>,
    /// Whether it is the first one of its episode or title. Only an event says so.
    pub is_first: bool,
    /// How far the clock there was from UTC, in minutes.
    pub utc_offset: Option<i32>,
    /// Where its date comes from.
    pub origin: Option<Origin>,
    /// What it was watched on.
    pub screen: Option<String>,
    /// The service it came from, which is stored.
    pub provider_id: Option<i32>,
    /// Whether the file is an export of Renar's, whose watches earn no badge.
    pub from_export: bool,
}

/// What tells an event apart from the others of its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct EventKey {
    /// The season.
    pub season: Option<i32>,
    /// The episode.
    pub episode: Option<i32>,
    /// When.
    pub watched_at: DateTime<Utc>,
    /// Whether it is the first one.
    pub is_first: bool,
}

/// The columns of many watches, each a list.
#[derive(Default)]
struct Columns<'a> {
    seasons: Vec<Option<i32>>,
    episodes: Vec<Option<i32>>,
    moments: Vec<DateTime<Utc>>,
    ratings: Vec<Option<i32>>,
    firsts: Vec<Option<bool>>,
    offsets: Vec<Option<i32>>,
    origins: Vec<Option<&'static str>>,
    screens: Vec<Option<&'a str>>,
    providers: Vec<Option<i32>>,
    from_export: Vec<Option<bool>>,
}

impl<'a> Columns<'a> {
    fn of(watches: &'a [RestoredWatch]) -> Self {
        let mut columns = Self::default();
        for watch in watches {
            let (season, episode) = watch.episode.unzip();
            columns.seasons.push(season);
            columns.episodes.push(episode);
            columns.moments.push(watch.at);
            columns.ratings.push(watch.rating);
            columns.firsts.push(watch.is_first.then_some(true));
            columns.offsets.push(watch.utc_offset);
            columns.origins.push(watch.origin.map(Origin::name));
            columns.screens.push(watch.screen.as_deref());
            columns.providers.push(watch.provider_id);
            columns.from_export.push(watch.from_export.then_some(true));
        }
        columns
    }
}

impl Work {
    /// The episodes an entry has as watched.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn watched_numbers(&mut self, entry: i32) -> Result<Vec<(i32, i32)>> {
        let list = "SELECT season, episode FROM episode_watches WHERE media_item_id = $1
            ORDER BY season, episode";
        let list = sqlx::query_as(list).bind(entry);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Adds episodes an entry doesn't have as watched, without events of their own. The caller
    /// holds the entry and leaves out those it has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn restore_episodes(&mut self, entry: i32, watches: &[RestoredWatch]) -> Result<()> {
        if watches.is_empty() {
            return Ok(());
        }
        let columns = Columns::of(watches);
        let add = "INSERT INTO episode_watches (media_item_id, season, episode, watched_at, rating,
                utc_offset_minutes, date_origin, screen, provider_id, from_export)
            SELECT $1, season, episode, at, rating, utc_offset, origin::dateorigin,
                screen::watchscreen, provider, from_export
            FROM unnest($2::int[], $3::int[], $4::timestamptz[], $5::int[], $6::int[], $7::text[],
                $8::text[], $9::int[], $10::bool[]) WITH ORDINALITY AS given (season, episode, at,
                rating, utc_offset, origin, screen, provider, from_export, place)
            ORDER BY place";
        let add = sqlx::query(add).bind(entry).bind(columns.seasons);
        let add = add.bind(columns.episodes).bind(columns.moments);
        let add = add.bind(columns.ratings).bind(columns.offsets);
        let add = add.bind(columns.origins).bind(columns.screens);
        let add = add.bind(columns.providers).bind(columns.from_export);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    /// What tells an entry's events apart.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn event_keys(&mut self, entry: i32) -> Result<Vec<EventKey>> {
        let list = "SELECT season, episode, watched_at, is_initial IS TRUE AS is_first
            FROM watch_events WHERE media_item_id = $1 ORDER BY id";
        let list = sqlx::query_as(list).bind(entry);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Adds events to an entry, which the caller holds.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn restore_events(&mut self, entry: i32, watches: &[RestoredWatch]) -> Result<()> {
        if watches.is_empty() {
            return Ok(());
        }
        let columns = Columns::of(watches);
        let add = "INSERT INTO watch_events (media_item_id, season, episode, watched_at, rating,
                is_initial, utc_offset_minutes, date_origin, screen, provider_id)
            SELECT $1, season, episode, at, rating, is_first, utc_offset, origin::dateorigin,
                screen::watchscreen, provider
            FROM unnest($2::int[], $3::int[], $4::timestamptz[], $5::int[], $6::bool[], $7::int[],
                $8::text[], $9::text[], $10::int[]) WITH ORDINALITY AS given
                (season, episode, at, rating, is_first, utc_offset, origin, screen, provider, place)
            ORDER BY place";
        let add = sqlx::query(add).bind(entry).bind(columns.seasons);
        let add = add.bind(columns.episodes).bind(columns.moments);
        let add = add.bind(columns.ratings).bind(columns.firsts);
        let add = add.bind(columns.offsets).bind(columns.origins);
        let add = add.bind(columns.screens).bind(columns.providers);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Grades seasons of an entry that have no grade yet.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn restore_season_ratings(
        &mut self,
        entry: i32,
        ratings: &[(i32, i32)],
    ) -> Result<()> {
        let (seasons, ratings): (Vec<i32>, Vec<i32>) = ratings.iter().copied().unzip();
        let add = "INSERT INTO season_ratings
                (media_item_id, season, rating, created_at, updated_at)
            SELECT $1, season, rating, $4, $4
            FROM unnest($2::int[], $3::int[]) AS given (season, rating)
            ON CONFLICT ON CONSTRAINT uq_item_season_rating DO NOTHING";
        let add = sqlx::query(add).bind(entry).bind(seasons).bind(ratings);
        add.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(())
    }
}

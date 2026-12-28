/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.186665
+ Revised: 	2026/12/28 08:29:14.264366
*/

//! The episodes of series.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An episode as a catalogue has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewEpisode {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// Its name.
    pub name: Option<String>,
    /// The day it is shown.
    pub air_date: Option<NaiveDate>,
    /// How long it runs.
    pub runtime: Option<i32>,
}

/// What is stored of a season.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct SeasonState {
    /// The number of its last episode.
    pub last: i32,
    /// How many it has.
    pub count: i32,
    /// The day that one was shown.
    pub shown_on: Option<NaiveDate>,
    /// Whether it is known how long any of its episodes runs.
    pub has_runtimes: bool,
}

impl Work {
    /// Keeps episodes of a series, new ones and those that changed. Gives how many are new. A
    /// runtime that isn't told any more stays.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn store_episodes(&mut self, title: i32, episodes: &[NewEpisode]) -> Result<usize> {
        let list = |read: fn(&NewEpisode) -> i32| episodes.iter().map(read).collect::<Vec<_>>();
        let names: Vec<Option<&str>> = episodes.iter().map(|one| one.name.as_deref()).collect();
        let days: Vec<Option<NaiveDate>> = episodes.iter().map(|one| one.air_date).collect();
        let runtimes: Vec<Option<i32>> = episodes.iter().map(|one| one.runtime).collect();
        // Those that are there as they are aren't offered: each would use up a number.
        let store = "WITH given AS (SELECT DISTINCT ON (season, number) *
                FROM unnest($2::int[], $3::int[], $4::text[], $5::date[], $6::int[]) WITH ORDINALITY
                    AS given (season, number, name, day, runtime, place)
                ORDER BY season, number, place)
            INSERT INTO episodes
                (title_id, season, episode_number, name, air_date, runtime_minutes, updated_at)
            SELECT $1, season, number, name, day, runtime, $7 FROM given
            WHERE NOT EXISTS (SELECT FROM episodes AS kept
                WHERE title_id = $1 AND kept.season = given.season AND episode_number = number
                    AND (kept.name, air_date, runtime_minutes) IS NOT DISTINCT FROM
                        (given.name, day, coalesce(runtime, runtime_minutes)))
            ORDER BY season, number
            ON CONFLICT ON CONSTRAINT uq_episode_key DO UPDATE SET name = excluded.name,
                air_date = excluded.air_date, updated_at = excluded.updated_at,
                runtime_minutes = coalesce(excluded.runtime_minutes, episodes.runtime_minutes)
            WHERE (episodes.name, episodes.air_date, episodes.runtime_minutes) IS DISTINCT FROM
                (excluded.name, excluded.air_date,
                coalesce(excluded.runtime_minutes, episodes.runtime_minutes))
            RETURNING xmax = 0";
        let store = sqlx::query_scalar(store)
            .bind(title)
            .bind(list(|one| one.season))
            .bind(list(|one| one.number))
            .bind(names)
            .bind(days)
            .bind(runtimes)
            .bind(Utc::now());
        let new: Vec<bool> = store.fetch_all(&mut *self.0).await?;
        Ok(new.into_iter().filter(|is_new| *is_new).count())
    }

    /// Makes a season what its catalogue lists: the episodes that aren't among these go. For a list
    /// that is whole and was told just now only; an empty one changes nothing. Gives how many went.
    /// Whoever watched one keeps that, and has their status looked at again. The caller holds the
    /// title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn replace_season(
        &mut self,
        (title, season): (i32, i32),
        episodes: &[NewEpisode],
    ) -> Result<u64> {
        if episodes.is_empty() {
            return Ok(0);
        }
        self.store_episodes(title, episodes).await?;
        let listed: Vec<i32> = episodes.iter().map(|one| one.number).collect();
        let delete = "DELETE FROM episodes
            WHERE title_id = $1 AND season = $2 AND episode_number <> ALL($3)";
        let delete = sqlx::query(delete).bind(title).bind(season).bind(listed);
        let gone = delete.execute(&mut *self.0).await?.rows_affected();
        self.settle_after_loss(title, gone).await?;
        Ok(gone)
    }

    async fn settle_after_loss(&mut self, title: i32, gone: u64) -> Result<()> {
        if gone > 0 {
            tracing::info!("title {title} lost {gone} episodes its catalogue doesn't list");
            self.settle_entries(title).await?;
        }
        Ok(())
    }

    /// Notes that the episodes of a title, if it has any, aren't those of the film catalogue, whose
    /// number it has now: they stand in until all of that one's are there
    /// ([`Work::end_borrowing`]).
    pub(super) async fn borrow_episodes(&mut self, title: i32) -> Result<()> {
        let note = "INSERT INTO borrowed_episodes (title_id)
            SELECT $1 WHERE EXISTS (SELECT FROM episodes WHERE title_id = $1)
            ON CONFLICT (title_id) DO UPDATE SET tried_at = NULL";
        let note = sqlx::query(note).bind(title);
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Whether a title's episodes are still those of another catalogue than its own.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn borrows_episodes(&mut self, title: i32) -> Result<bool> {
        let find = "SELECT EXISTS (SELECT FROM borrowed_episodes WHERE title_id = $1)";
        let find = sqlx::query_scalar(find).bind(title);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    /// When the title's own catalogue was last asked for the episodes that another one lent, and didn't
    /// give them all.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn tried_to_end_borrowing(&mut self, title: i32) -> Result<Option<DateTime<Utc>>> {
        let find = "SELECT tried_at FROM borrowed_episodes WHERE title_id = $1";
        let find = sqlx::query_scalar(find).bind(title);
        let tried: Option<Option<DateTime<Utc>>> = find.fetch_optional(&mut *self.0).await?;
        Ok(tried.flatten())
    }

    /// Writes that moment down, or forgets it, so that the next who wants to know asks again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn note_borrowing_try(
        &mut self,
        title: i32,
        at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let note = "UPDATE borrowed_episodes SET tried_at = $2 WHERE title_id = $1";
        let note = sqlx::query(note).bind(title).bind(at);
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives a season of a lent list the names, days and lengths of the title's own catalogue, if both
    /// number it alike. Another one stays as it is: one half of it here and the other somewhere else in
    /// the lent list would be there twice, or not at all. The caller holds the title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn refresh_lent_season(
        &mut self,
        (title, season): (i32, i32),
        episodes: &[NewEpisode],
    ) -> Result<()> {
        let list = "SELECT episode_number FROM episodes WHERE title_id = $1 AND season = $2
            ORDER BY episode_number";
        let list = sqlx::query_scalar(list).bind(title).bind(season);
        let lent: Vec<i32> = list.fetch_all(&mut *self.0).await?;
        let mut own: Vec<i32> = episodes.iter().map(|one| one.number).collect();
        own.sort_unstable();
        own.dedup();
        if lent == own {
            self.store_episodes(title, episodes).await?;
        }
        Ok(())
    }

    /// Ends the borrowing with the whole list of the title's own catalogue: what isn't in it goes,
    /// specials too. All at once, as half of it would mix two ways to number them. The caller holds the
    /// title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn end_borrowing(&mut self, title: i32, episodes: &[NewEpisode]) -> Result<()> {
        self.store_episodes(title, episodes).await?;
        let seasons: Vec<i32> = episodes.iter().map(|one| one.season).collect();
        let numbers: Vec<i32> = episodes.iter().map(|one| one.number).collect();
        let delete = "DELETE FROM episodes WHERE title_id = $1 AND (season, episode_number) NOT IN
            (SELECT * FROM unnest($2::int[], $3::int[]))";
        let delete = sqlx::query(delete).bind(title).bind(seasons).bind(numbers);
        let gone = delete.execute(&mut *self.0).await?.rows_affected();
        let end = sqlx::query("DELETE FROM borrowed_episodes WHERE title_id = $1").bind(title);
        end.execute(&mut *self.0).await?;
        self.settle_after_loss(title, gone).await
    }

    /// What is stored of a season; none when nothing is.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn season_state(&mut self, title: i32, season: i32) -> Result<Option<SeasonState>> {
        let find = "SELECT episode_number AS last, air_date AS shown_on,
                (SELECT count(*)::int FROM episodes WHERE title_id = $1 AND season = $2) AS count,
                EXISTS (SELECT FROM episodes WHERE title_id = $1 AND season = $2
                    AND runtime_minutes IS NOT NULL) AS has_runtimes
            FROM episodes WHERE title_id = $1 AND season = $2
            ORDER BY episode_number DESC LIMIT 1";
        let find = sqlx::query_as(find).bind(title).bind(season);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Which of these seasons have episodes stored. None of a title whose episodes are another
    /// catalogue's.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn known_seasons(&mut self, title: i32, seasons: &[i32]) -> Result<Vec<i32>> {
        let list = "SELECT DISTINCT season FROM episodes WHERE title_id = $1 AND season = ANY($2)
            AND NOT EXISTS (SELECT FROM borrowed_episodes WHERE title_id = $1)";
        let list = sqlx::query_scalar(list).bind(title).bind(seasons);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

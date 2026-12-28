/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.845709
+ Revised: 	2026/12/28 08:29:14.167210
*/

//! Giving a title that was made without a catalogue's number the one it turns out to have.

use chrono::Utc;
use sqlx::{Acquire, Postgres, Transaction};

use super::{Identity, Title, TitleSpec};
use crate::{Failure, Result, Work};

const NUMBERS: &[&str] = &["uq_title_tmdb", "uq_title_tvdb", "uq_title_key"];

/// What is known of a title that is there already. The name replaces the one it has; the rest only
/// fills what it lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fill {
    /// Its name.
    pub title: Option<String>,
    /// Its poster.
    pub poster_url: Option<String>,
    /// How long it runs.
    pub runtime_minutes: Option<i32>,
    /// How many episodes it has.
    pub total_episodes: Option<i32>,
}

/// Writes the number down. Whether nobody else has it.
async fn write_number(
    point: &mut Transaction<'_, Postgres>,
    (id, number): (i32, Identity<'_>),
    fill: &Fill,
) -> Result<bool> {
    let (film_number, series_number) = match number {
        Identity::Tmdb(id) => (Some(id), None),
        Identity::Tvdb(id) => (None, Some(id)),
        Identity::Work(_) | Identity::Name(_) => return Ok(false),
    };
    let write = "UPDATE titles SET tmdb_id = coalesce($2, tmdb_id),
            tvdb_id = coalesce($3, tvdb_id), title_key = NULL,
            title = coalesce(nullif($4, ''), title),
            poster_url = coalesce(nullif(poster_url, ''), $5),
            runtime_minutes = coalesce(nullif(runtime_minutes, 0), nullif($6, 0)),
            total_episodes = coalesce(nullif(total_episodes, 0), nullif($7, 0)), updated_at = $8
        WHERE id = $1";
    let write = sqlx::query(write)
        .bind(id)
        .bind(film_number)
        .bind(series_number)
        .bind(&fill.title)
        .bind(&fill.poster_url)
        .bind(fill.runtime_minutes)
        .bind(fill.total_episodes)
        .bind(Utc::now());
    match write.execute(&mut **point).await.map_err(Failure::from) {
        Ok(_) => Ok(true),
        Err(failure) if failure.is_duplicate_of(NUMBERS) => Ok(false),
        Err(failure) => Err(failure),
    }
}

/// Whose title may be given the number at the film catalogue that belongs to its number at
/// `TheTVDB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adopts {
    /// One nobody uses but this account: the two numbers may be tied by what its file says.
    OwnOf(i32),
    /// Anyone's: the film catalogue itself ties the two.
    Anyones,
}

impl Work {
    /// Gives a title its number at the film catalogue or at `TheTVDB`. Whether nobody else has it:
    /// when another title does, nothing changes. What the film catalogue told of it until now was about
    /// another number, so it goes.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn give_number(
        &mut self,
        title: i32,
        number: Identity<'_>,
        fill: &Fill,
    ) -> Result<bool> {
        let mut point = self.0.begin().await?;
        let is_free = write_number(&mut point, (title, number), fill).await?;
        if is_free {
            point.commit().await?;
            if matches!(number, Identity::Tmdb(_)) {
                self.forget_answers(title).await?;
                self.borrow_episodes(title).await?;
            }
        } else {
            point.rollback().await?;
        }
        Ok(is_free)
    }

    /// Gives a title its number at the film catalogue or at `TheTVDB`, unless it has one that
    /// counts for more. When another title has that number already, this one is joined to it, for
    /// everybody: a file's word isn't enough for that ([`Work::give_number`]).
    /// Gives the pictures that nothing shows any more after that: see [`Work::merge_titles`].
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn claim_number(
        &mut self,
        title: &Title,
        number: Identity<'_>,
        fill: &Fill,
    ) -> Result<Vec<i32>> {
        let is_known = match number {
            Identity::Tmdb(_) => title.tmdb_id.is_some(),
            _ => title.tmdb_id.is_some() || title.tvdb_id.is_some(),
        };
        if is_known {
            return Ok(Vec::new());
        }
        if self.give_number(title.id, number, fill).await? {
            return Ok(Vec::new());
        }
        let holder = self.find_title(title.kind, number).await?;
        let Some(holder) = holder.filter(|holder| holder.id != title.id) else {
            tracing::info!(
                "the number of title {} is another's, which is gone",
                title.id
            );
            return Ok(Vec::new());
        };
        self.merge_titles(title.id, holder.id).await
    }

    /// The title that has the number a title is about to be given, if another one does: the two are
    /// joined then ([`Work::claim_number`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn holder_beside(
        &mut self,
        title: &Title,
        number: Identity<'_>,
    ) -> Result<Option<i32>> {
        let holder = self.find_title(title.kind, number).await?;
        Ok(holder.map(|holder| holder.id).filter(|id| *id != title.id))
    }

    /// The title that has only the number at `TheTVDB` of a spec with both, locked.
    pub(super) async fn half_numbered(&mut self, spec: &TitleSpec) -> Result<Option<Title>> {
        let (Some(_), Some(number)) = (spec.tmdb_id, spec.tvdb_id) else {
            return Ok(None);
        };
        let held = self.find_title(spec.kind, Identity::Tvdb(number)).await?;
        let Some(held) = held.filter(|held| held.tmdb_id.is_none()) else {
            return Ok(None);
        };
        // Somebody may have numbered it while this waited for it.
        let held = self.lock_title(held.id).await?;
        Ok(held.filter(|held| held.tmdb_id.is_none()))
    }

    /// Gives such a title its number at the film catalogue. None when it isn't to be given one, or
    /// another title has it.
    pub(super) async fn adopt_title(
        &mut self,
        held: &Title,
        (spec, adopts): (&TitleSpec, Adopts),
    ) -> Result<Option<Title>> {
        let Some(number) = spec.tmdb_id else {
            return Ok(None);
        };
        if let Adopts::OwnOf(user) = adopts
            && self.is_used_by_others(held.id, user).await?
        {
            return Ok(None);
        }
        let fill = Fill {
            title: Some(spec.title.clone()),
            poster_url: spec.poster_url.clone(),
            runtime_minutes: spec.runtime_minutes,
            total_episodes: spec.total_episodes,
        };
        let number = Identity::Tmdb(number);
        if self.give_number(held.id, number, &fill).await? {
            return self.title(held.id).await;
        }
        Ok(None)
    }
}

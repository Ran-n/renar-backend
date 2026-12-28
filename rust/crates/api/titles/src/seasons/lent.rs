/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 08:29:07.740912
+ Revised: 	2026/12/28 08:29:07.740912
*/

//! A series that has the episodes of `TheTVDB` until all of its own catalogue's are there. The two number
//! them in different ways, so one list takes the other's place in one go, never season by season.
//!
//! An answer that can't all be read is still that catalogue's last word: what could be read of it is
//! taken, as it is of any other series. Without an answer for every season the old list stays, and nobody
//! asks for them all again for some hours.

use std::time::Instant;

use chrono::{TimeDelta, Utc};
use renar_api_shared::{ApiError, App};
use renar_platform_database::NewEpisode;

use super::{Season, Series, Synced, is_over};

/// How long after a try that didn't end the borrowing the next one is.
const AGAIN: TimeDelta = TimeDelta::hours(6);

/// What the catalogue said of the seasons that it was asked for.
#[derive(Default)]
struct Answers {
    seasons: Vec<(i32, Season, Vec<NewEpisode>)>,
}

impl Answers {
    fn is_answered(&self) -> bool {
        let mut came = self.seasons.iter().map(|(_, came, _)| *came);
        came.all(|came| came != Season::Unanswered)
    }

    /// Every episode that could be read.
    fn episodes(self) -> Vec<NewEpisode> {
        let every = self.seasons.into_iter();
        every.flat_map(|(_, _, episodes)| episodes).collect()
    }
}

/// Whether the catalogue was asked for all of them lately, in vain.
async fn was_tried(app: &App, title: i32) -> Result<bool, ApiError> {
    let mut work = app.database.begin().await?;
    let tried = work.tried_to_end_borrowing(title).await?;
    Ok(tried.is_some_and(|tried| tried > Utc::now() - AGAIN))
}

/// Has the next who wants the episodes of a series ask its catalogue again, however short ago that was
/// tried: for who keeps trying at a pace of their own.
///
/// # Errors
///
/// When the database fails.
pub async fn try_lent_again(app: &App, title: i32) -> Result<(), ApiError> {
    let mut work = app.database.begin().await?;
    work.note_borrowing_try(title, None).await?;
    Ok(work.commit().await?)
}

impl Series<'_> {
    /// Asks for every season of the series, and puts them in the place of the lent ones once all are
    /// answered.
    pub(super) async fn fetch_own(
        self,
        app: &App,
        (seasons, until): (i32, Option<Instant>),
    ) -> Result<Synced, ApiError> {
        if was_tried(app, self.title.id).await? {
            return Ok(Synced::Partly);
        }
        let mut answers = Answers::default();
        for season in 1..=seasons {
            if is_over(until) {
                self.keep_lent(app, &answers).await?;
                return Ok(Synced::Partly);
            }
            let (came, episodes) = self.ask(app, (season, None)).await?;
            answers.seasons.push((season, came, episodes));
        }
        if !answers.is_answered() {
            self.keep_lent(app, &answers).await?;
            return Ok(Synced::Partly);
        }
        let Some(mut work) = self.hold(app).await? else {
            return Ok(Synced::Partly);
        };
        let episodes = answers.episodes();
        if episodes.is_empty() {
            // It has none at all: the lent ones are better than nothing.
            work.note_borrowing_try(self.title.id, Some(Utc::now()))
                .await?;
        } else {
            work.end_borrowing(self.title.id, &episodes).await?;
        }
        work.commit().await?;
        Ok(Synced::Whole)
    }

    /// Leaves the lent list, with what fits it of the answers there are. A try that only ran out of time
    /// isn't remembered: the next one finds its answers kept and gets further.
    async fn keep_lent(self, app: &App, answers: &Answers) -> Result<(), ApiError> {
        let Some(mut work) = self.hold(app).await? else {
            return Ok(());
        };
        let title = self.title.id;
        for (season, came, episodes) in &answers.seasons {
            if *came == Season::Listed {
                work.refresh_lent_season((title, *season), episodes).await?;
            }
        }
        if !answers.is_answered() {
            work.note_borrowing_try(title, Some(Utc::now())).await?;
        }
        Ok(work.commit().await?)
    }
}

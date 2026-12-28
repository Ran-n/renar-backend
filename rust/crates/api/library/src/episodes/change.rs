/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:42:53.029786
+ Revised: 	2026/12/28 08:29:08.880342
*/

//! The entry of a change to a season's episodes, and what follows the change.

use axum::http::StatusCode;
use chrono::{NaiveDate, Utc};
use renar_api_shared::{Answer, ApiError, Call, Fields, Flag, json};
use renar_api_titles::ensure_seasons;
use renar_model_library::Cause;
use renar_model_titles::Kind;
use renar_platform_database::library::Moment;
use renar_platform_database::{Account, Entry, Work};

use crate::owned::{held, owned};
use crate::summary::Summary;

const ONLY_SERIES: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Only a TV show has episodes",
);
/// A change to the episodes of one season, with the entry held for it.
pub(super) struct Change {
    pub(super) work: Work,
    pub(super) account: Account,
    pub(super) entry: Entry,
    pub(super) season: i32,
    /// The day it is for whoever makes the change. All of the request goes by it: what may be marked,
    /// and whether that is all there is.
    pub(super) today: NaiveDate,
    watched: Watch,
    was_complete: bool,
}

/// Holds the entry for a change to a season, its episodes known as far as they can be. A title
/// that isn't a series can only have episodes taken away.
pub(super) async fn hold(
    call: &Call,
    id: i64,
    (season, watched): (i32, Watch),
) -> Result<Change, ApiError> {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let entry = owned(&mut work, &account, id).await?;
    if watched == Watch::Marked && entry.title.kind != Kind::Series {
        return Err(ONLY_SERIES);
    }
    drop(work);
    ensure_seasons(&call.app, &entry.title, &[season]).await?;
    let mut work = call.app.database.begin().await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let today = call.asked.latest_day(Utc::now());
    let was_complete = !work
        .completed_seasons(&entry, (Some(season), today))
        .await?
        .is_empty();
    Ok(Change {
        work,
        account,
        entry,
        season,
        today,
        watched,
        was_complete,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Watch {
    Marked,
    Unmarked,
}

/// Whether a change wrote or removed a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rows {
    Changed,
    Same,
}

impl From<bool> for Rows {
    /// From whether a removal found anything.
    fn from(has_removed: bool) -> Self {
        if has_removed {
            Self::Changed
        } else {
            Self::Same
        }
    }
}

impl Watch {
    pub(super) fn read(fields: &mut Fields) -> Self {
        if fields.or("watched", &Flag, true) {
            Self::Marked
        } else {
            Self::Unmarked
        }
    }
}

impl Change {
    /// The moment with the place of the entry's last watch.
    pub(super) async fn placed(&mut self, mut moment: Moment) -> Result<Moment, ApiError> {
        moment.place = self.work.last_place(self.entry.id).await?;
        Ok(moment)
    }

    /// Brings the entry up to date, commits, tells whoever should know and answers. A change
    /// that changed no row leaves the progress alone: with none it was typed in.
    pub(super) async fn finish(mut self, call: &Call, rows: Rows) -> Answer {
        if rows == Rows::Changed {
            let cause = match self.watched {
                Watch::Marked => Cause::Marking,
                Watch::Unmarked => Cause::Unmarking,
            };
            let follow = self.work.follow_watches(&self.entry, (cause, self.today));
            follow.await?;
        }
        self.work.commit().await?;
        call.app.events.publish(self.account.id, "library_changed");
        if rows == Rows::Changed {
            call.app.watched(self.account.id);
        }
        let mut work = call.app.database.begin().await?;
        let is_complete = !work
            .completed_seasons(&self.entry, (Some(self.season), self.today))
            .await?
            .is_empty();
        let mut summary = Summary::of(&mut work, self.entry.id).await?;
        summary.season_completed = !self.was_complete && is_complete;
        json(StatusCode::OK, &summary)
    }
}

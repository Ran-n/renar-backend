/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.399728
+ Revised: 	2026/12/25 17:25:31.038790
*/

//! Marking episodes as watched, or not.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Fields, Flag, List, Whole, json};
use renar_api_titles::ensure_seasons;
use renar_model_titles::Kind;
use renar_platform_database::library::{Moment, Origin, Scope};
use renar_platform_database::{Account, Entry, Work};

use crate::owned::{held, number, owned};
use crate::requests::{LARGEST, WatchDate};
use crate::summary::Summary;

const ONLY_SERIES: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Only a TV show has episodes",
);
const MOST_AT_ONCE: usize = 500;

/// A change to the episodes of one season, with the entry held for it.
struct Change {
    work: Work,
    account: Account,
    entry: Entry,
    season: i32,
    was_complete: bool,
}

/// Holds the entry for a change to a season, its episodes known as far as they can be. A title
/// that isn't a series can only have episodes taken away.
async fn hold(call: &Call, id: i64, (season, watched): (i32, Watch)) -> Result<Change, ApiError> {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let entry = owned(&mut work, &account, id).await?;
    if watched == Watch::Marked && entry.title.kind != Kind::Series {
        return Err(ONLY_SERIES);
    }
    drop(work);
    ensure_seasons(&call.app, &entry.title, &[season]).await?;
    let mut work = call.app.database.begin().await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let was_complete = !work
        .completed_seasons(&entry, Some(season))
        .await?
        .is_empty();
    Ok(Change {
        work,
        account,
        entry,
        season,
        was_complete,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Watch {
    Marked,
    Unmarked,
}

/// Whether a change wrote or removed a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rows {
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
    fn read(fields: &mut Fields) -> Self {
        if fields.or("watched", &Flag, true) {
            Self::Marked
        } else {
            Self::Unmarked
        }
    }
}

impl Change {
    /// The moment with the place of the entry's last watch.
    async fn placed(&mut self, mut moment: Moment) -> Result<Moment, ApiError> {
        moment.place = self.work.last_place(self.entry.id).await?;
        Ok(moment)
    }

    /// Brings the entry up to date, commits, tells whoever should know and answers. A change
    /// that changed no row leaves the progress alone: with none it was typed in.
    async fn finish(mut self, call: &Call, rows: Rows) -> Answer {
        if rows == Rows::Changed {
            self.work.follow_watches(&self.entry).await?;
        }
        self.work.commit().await?;
        call.app.events.publish(self.account.id, "library_changed");
        if rows == Rows::Changed {
            call.app.watched(self.account.id).await;
        }
        let mut work = call.app.database.begin().await?;
        let is_complete = !work
            .completed_seasons(&self.entry, Some(self.season))
            .await?
            .is_empty();
        let mut summary = Summary::of(&mut work, self.entry.id).await?;
        summary.season_completed = !self.was_complete && is_complete;
        json(StatusCode::OK, &summary)
    }
}

/// The body of `PUT /media/{item_id}/episodes/{season}/{episode}`.
struct Mark {
    date: WatchDate,
    watched: Watch,
    rating: Option<i32>,
}

fn read_mark(fields: &mut Fields) -> Mark {
    Mark {
        date: WatchDate::read(fields),
        watched: Watch::read(fields),
        rating: fields
            .optional("rating", &Whole::between(1, 100))
            .map(number),
    }
}

async fn mark(
    change: &mut Change,
    (episode, sent): (i32, &Mark),
    header: Option<i32>,
) -> Result<(), ApiError> {
    let (entry, season) = (change.entry.id, change.season);
    let title = change.entry.title.id;
    if let Some((number, day)) = change
        .work
        .first_unaired(title, (season, &[episode]))
        .await?
    {
        return Err(unaired(season, number, day));
    }
    if change
        .work
        .episode_watch(entry, (season, episode))
        .await?
        .is_none()
    {
        let moment = sent.date.moment(header, Origin::Marked)?;
        let moment = change.placed(moment).await?;
        change
            .work
            .mark_episodes(entry, (&[(season, episode)], &moment))
            .await?;
    }
    let scope = Scope::Episode(season, episode);
    Ok(change.work.grade((entry, scope), sent.rating).await?)
}

fn unaired(season: i32, episode: i32, day: chrono::NaiveDate) -> ApiError {
    let reason = format!("S{season:02}E{episode:02} has not aired yet (air date: {day})");
    ApiError::Explained(StatusCode::UNPROCESSABLE_ENTITY, reason)
}

/// `PUT /media/{item_id}/episodes/{season}/{episode}`
pub async fn set(mut call: Call) -> Answer {
    let sent = call.json().await?;
    drop(call.app.signed_in(&call.asked).await?);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let season = number(path.required("season", &Whole::between(0, LARGEST)));
    let episode = number(path.required("episode", &Whole::between(0, LARGEST)));
    let mut fields = sent.fields();
    let body = read_mark(&mut fields);
    Fields::finish_all([path, fields])?;
    let mut change = hold(&call, id, (season, body.watched)).await?;
    let rows = if body.watched == Watch::Marked {
        let header = call.asked.utc_offset();
        mark(&mut change, (episode, &body), header).await?;
        Rows::Changed
    } else {
        let entry = change.entry.id;
        let removed = change
            .work
            .unmark_episodes(entry, (season, &[episode]))
            .await?;
        Rows::from(removed)
    };
    change.finish(&call, rows).await
}

/// The body of `POST /media/{item_id}/episodes/bulk`.
struct Bulk {
    date: WatchDate,
    season: i32,
    episodes: Vec<i32>,
    watched: Watch,
}

fn read_bulk(fields: &mut Fields) -> Bulk {
    let date = WatchDate::read(fields);
    let season = fields.required("season", &Whole::between(0, LARGEST));
    let list = List::counted(Whole::between(0, LARGEST), (1, MOST_AT_ONCE));
    let mut episodes: Vec<i32> = Vec::new();
    for episode in fields.required("episodes", &list).into_iter().map(number) {
        if !episodes.contains(&episode) {
            episodes.push(episode);
        }
    }
    Bulk {
        date,
        season: number(season),
        episodes,
        watched: Watch::read(fields),
    }
}

async fn mark_all(change: &mut Change, sent: &Bulk, header: Option<i32>) -> Result<(), ApiError> {
    let (entry, season) = (change.entry.id, change.season);
    let title = change.entry.title.id;
    let unaired_one = change
        .work
        .first_unaired(title, (season, &sent.episodes))
        .await?;
    if let Some((episode, day)) = unaired_one {
        return Err(unaired(season, episode, day));
    }
    let origin = if sent.episodes.len() > 1 {
        Origin::Bulk
    } else {
        Origin::Marked
    };
    let moment = sent.date.moment(header, origin)?;
    let moment = change.placed(moment).await?;
    let episodes: Vec<(i32, i32)> = sent.episodes.iter().map(|one| (season, *one)).collect();
    Ok(change
        .work
        .mark_episodes(entry, (&episodes, &moment))
        .await?)
}

/// `POST /media/{item_id}/episodes/bulk`
pub async fn bulk(mut call: Call) -> Answer {
    let sent = call.json().await?;
    drop(call.app.signed_in(&call.asked).await?);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let mut fields = sent.fields();
    let body = read_bulk(&mut fields);
    Fields::finish_all([path, fields])?;
    let mut change = hold(&call, id, (body.season, body.watched)).await?;
    let rows = if body.watched == Watch::Marked {
        let header = call.asked.utc_offset();
        mark_all(&mut change, &body, header).await?;
        Rows::Changed
    } else {
        let entry = change.entry.id;
        let season = change.season;
        let removed = change
            .work
            .unmark_episodes(entry, (season, &body.episodes))
            .await?;
        Rows::from(removed)
    };
    change.finish(&call, rows).await
}

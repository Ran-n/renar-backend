/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.399728
+ Revised: 	2026/12/28 04:21:21.128693
*/

//! Marking episodes as watched, or not.

use axum::http::StatusCode;
use chrono::{NaiveDate, Utc};
use renar_api_shared::{Answer, ApiError, Call, Fields, List, Whole};
use renar_platform_database::library::{Origin, Scope};

use super::change::{Change, Rows, Watch, hold};
use crate::owned::number;
use crate::requests::{LARGEST, WatchDate};

const MOST_AT_ONCE: usize = 500;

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

/// The clock of whoever marks something.
#[derive(Clone, Copy)]
struct Clock {
    /// How far it is from UTC, if they say.
    offset: Option<i32>,
    /// The day it is there.
    today: NaiveDate,
}

impl Clock {
    fn of(call: &Call) -> Self {
        Self {
            offset: call.asked.utc_offset(),
            today: call.asked.latest_day(Utc::now()),
        }
    }
}

async fn mark(
    change: &mut Change,
    (episode, sent): (i32, &Mark),
    clock: Clock,
) -> Result<(), ApiError> {
    let (entry, season) = (change.entry.id, change.season);
    let title = change.entry.title.id;
    if let Some((number, day)) = change
        .work
        .first_unaired(title, (season, &[episode]), clock.today)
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
        let moment = sent.date.moment(clock.offset, Origin::Marked)?;
        let moment = change.placed(moment).await?;
        change
            .work
            .mark_episodes(entry, (&[(season, episode)], &moment))
            .await?;
    }
    let scope = Scope::Episode(season, episode);
    Ok(change.work.grade((entry, scope), sent.rating).await?)
}

fn unaired(season: i32, episode: i32, day: NaiveDate) -> ApiError {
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
        let clock = Clock::of(&call);
        mark(&mut change, (episode, &body), clock).await?;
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

async fn mark_all(change: &mut Change, sent: &Bulk, clock: Clock) -> Result<(), ApiError> {
    let (entry, season) = (change.entry.id, change.season);
    let title = change.entry.title.id;
    let unaired_one = change
        .work
        .first_unaired(title, (season, &sent.episodes), clock.today)
        .await?;
    if let Some((episode, day)) = unaired_one {
        return Err(unaired(season, episode, day));
    }
    let origin = if sent.episodes.len() > 1 {
        Origin::Bulk
    } else {
        Origin::Marked
    };
    let moment = sent.date.moment(clock.offset, origin)?;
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
        let clock = Clock::of(&call);
        mark_all(&mut change, &body, clock).await?;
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

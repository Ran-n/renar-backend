/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.685878
+ Revised: 	2026/12/25 17:09:57.685878
*/

//! Watching something again: noting it, listing the times, grading one and taking one away.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, Call, Fields, Whole, json, moment};
use renar_model_library::Status;
use renar_platform_database::library::{Origin, REWATCH_BEFORE_FIRST, Scope, WatchEvent};
use renar_platform_database::{Account, Entry, Work};
use serde::Serialize;

use crate::owned::{held, number, owned};
use crate::requests::{LARGEST, Named, WatchDate, unprocessable};
use crate::summary::Summary;

const NO_EVENT: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Rewatch event not found");
const NO_REWATCH: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "No rewatch to undo");
const MOST_LISTED: i64 = 200;

/// The scope an event belongs to.
pub fn scope_of(event: &WatchEvent) -> Scope {
    match (event.season, event.episode) {
        (Some(season), Some(episode)) => Scope::Episode(season, episode),
        _ => Scope::Whole,
    }
}

/// An entry held for a change of its watches.
pub struct Held {
    pub work: Work,
    pub account: Account,
    pub entry: Entry,
}

impl Held {
    /// The entry of whoever is signed in, locked.
    pub async fn take(call: &Call, id: i64) -> Result<Self, ApiError> {
        let (mut work, account) = call.app.signed_in(&call.asked).await?;
        let entry = owned(&mut work, &account, id).await?;
        let entry = held(&mut work, &account, entry.id).await?;
        Ok(Self {
            work,
            account,
            entry,
        })
    }

    /// The event of this entry that a request names.
    pub async fn event(&mut self, id: i64) -> Result<WatchEvent, ApiError> {
        let found = self.work.watch_event(self.entry.id, id).await?;
        found.ok_or(NO_EVENT)
    }

    /// Commits and tells the owner's open apps.
    pub async fn commit(self, call: &Call) -> Result<i32, ApiError> {
        self.work.commit().await?;
        call.app.events.publish(self.account.id, "library_changed");
        Ok(self.entry.id)
    }

    /// The same for a change that others, such as badges, are worked out from.
    pub async fn commit_watched(self, call: &Call) -> Result<i32, ApiError> {
        let account = self.account.id;
        let id = self.commit(call).await?;
        call.app.watched(account).await;
        Ok(id)
    }
}

/// The answer with where an entry stands now.
pub async fn summed(call: &Call, id: i32) -> Answer {
    let mut work = call.app.database.begin().await?;
    json(StatusCode::OK, &Summary::of(&mut work, id).await?)
}

/// The body of both ways of `/media/{item_id}/rewatch`.
struct Again {
    date: WatchDate,
    named: Named,
}

async fn read_again(call: &mut Call) -> Result<(i64, Again), ApiError> {
    let sent = call.json().await?;
    drop(call.app.signed_in(&call.asked).await?);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let mut fields = sent.fields();
    let again = Again {
        date: WatchDate::read(&mut fields),
        named: Named::read(&mut fields, LARGEST),
    };
    Fields::finish_all([path, fields])?;
    Ok((id, again))
}

/// Only what was watched can be watched again: this never marks something first.
async fn check_seen(held: &mut Held, scope: Scope) -> Result<(), ApiError> {
    match scope {
        Scope::Episode(season, episode) => {
            let watch = held.work.episode_watch(held.entry.id, (season, episode));
            if watch.await?.is_none() {
                return Err(unprocessable(
                    "Mark this episode watched before rewatching it",
                ));
            }
        }
        Scope::Whole if held.entry.status != Status::Completed => {
            return Err(unprocessable(
                "Mark this title as finished before rewatching it",
            ));
        }
        Scope::Whole => {}
    }
    Ok(())
}

/// `POST /media/{item_id}/rewatch`
pub async fn add(mut call: Call) -> Answer {
    let (id, again) = read_again(&mut call).await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let entry = owned(&mut work, &account, id).await?;
    let scope = again.named.scope()?;
    let entry = held(&mut work, &account, entry.id).await?;
    let mut held = Held {
        work,
        account,
        entry,
    };
    check_seen(&mut held, scope).await?;
    let mut moment = again.date.moment(call.asked.utc_offset(), Origin::Marked)?;
    moment.place = held.work.last_place(held.entry.id).await?;
    let at = (held.entry.id, scope);
    if !held.work.is_after_first_watch(at, moment.at).await? {
        return Err(unprocessable(REWATCH_BEFORE_FIRST));
    }
    held.work.add_rewatch(at, &moment).await?;
    held.work.refresh_last_watched(held.entry.id).await?;
    let id = held.commit_watched(&call).await?;
    summed(&call, id).await
}

/// `DELETE /media/{item_id}/rewatch`
pub async fn undo(mut call: Call) -> Answer {
    #[derive(Serialize)]
    struct Undone {
        #[serde(flatten)]
        summary: Summary,
        rating_cleared: bool,
    }
    let (id, again) = read_again(&mut call).await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let entry = owned(&mut work, &account, id).await?;
    let scope = again.named.scope()?;
    let entry = held(&mut work, &account, entry.id).await?;
    let mut held = Held {
        work,
        account,
        entry,
    };
    let at = (held.entry.id, scope);
    let rewatch = held.work.latest_rewatch(at).await?.ok_or(NO_REWATCH)?;
    let before = held.work.carried_rating(at).await?;
    held.work.delete_event(rewatch.id).await?;
    held.work.sync_rating(at).await?;
    let after = held.work.carried_rating(at).await?;
    let entry = held.work.entry(held.entry.id.into()).await?;
    held.work
        .reset_last_watched(entry.as_ref().unwrap_or(&held.entry))
        .await?;
    let id = held.commit_watched(&call).await?;
    let mut work = call.app.database.begin().await?;
    let out = Undone {
        summary: Summary::of(&mut work, id).await?,
        rating_cleared: before != after,
    };
    json(StatusCode::OK, &out)
}

/// One time something was watched.
#[derive(Serialize)]
struct Time {
    id: i32,
    #[serde(serialize_with = "moment")]
    watched_at: DateTime<Utc>,
    rating: Option<i32>,
    is_initial: bool,
    utc_offset_minutes: Option<i32>,
    date_origin: Option<String>,
    screen: Option<String>,
    provider_id: Option<i32>,
}

/// `GET /media/{item_id}/rewatch-events`
pub async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let named = Named::read(&mut query, i64::MAX);
    let limit = query.or("limit", &Whole::between(1, MOST_LISTED), MOST_LISTED);
    let offset = query.or("offset", &Whole::from(0), 0);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    Fields::finish_all([query, path])?;
    let entry = owned(&mut work, &account, id).await?;
    let scope = named.both()?;
    let events = work.watch_events(entry.id, scope, (limit, offset)).await?;
    let times: Vec<Time> = events
        .into_iter()
        .map(|event| Time {
            id: event.id,
            watched_at: event.watched_at,
            rating: event.rating,
            is_initial: event.is_initial == Some(true),
            utc_offset_minutes: event.utc_offset_minutes,
            date_origin: event.date_origin,
            screen: event.screen,
            provider_id: event.provider_id,
        })
        .collect();
    json(StatusCode::OK, &times)
}

fn event_path(call: &Call) -> (Fields, i64, i64) {
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let event = path.required("event_id", &Whole::any());
    (path, id, event)
}

/// `DELETE /media/{item_id}/rewatch-events/{event_id}`
pub async fn remove(call: Call) -> Answer {
    drop(call.app.signed_in(&call.asked).await?);
    let (path, id, event) = event_path(&call);
    path.finish()?;
    let mut held = Held::take(&call, id).await?;
    let event = held.event(event).await?;
    let at = (held.entry.id, scope_of(&event));
    let latest = held.work.latest_event(at).await?;
    held.work.delete_event(event.id).await?;
    if latest.is_some_and(|latest| latest.id == event.id) {
        held.work.sync_rating(at).await?;
    }
    let entry = held.work.entry(held.entry.id.into()).await?;
    held.work
        .reset_last_watched(entry.as_ref().unwrap_or(&held.entry))
        .await?;
    let id = held.commit_watched(&call).await?;
    summed(&call, id).await
}

/// `PATCH /media/{item_id}/rewatch-events/{event_id}`
pub async fn rate(mut call: Call) -> Answer {
    let sent = call.json().await?;
    drop(call.app.signed_in(&call.asked).await?);
    let (path, id, event) = event_path(&call);
    let mut fields = sent.fields();
    let rating = fields.optional("rating", &Whole::between(1, 100));
    Fields::finish_all([path, fields])?;
    let rating = rating.map(number);
    let mut held = Held::take(&call, id).await?;
    let event = held.event(event).await?;
    let at = (held.entry.id, scope_of(&event));
    held.work.set_event_rating(event.id, rating).await?;
    let latest = held.work.latest_event(at).await?;
    if latest.is_some_and(|latest| latest.id == event.id) {
        held.work.copy_grade(at, rating).await?;
    }
    let id = held.commit(&call).await?;
    summed(&call, id).await
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.170029
+ Revised: 	2026/12/29 23:41:39.831497
*/

//! Giving a watch another date.

use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, Call, Fields, Whole};
use renar_model_library::Status;
use renar_model_titles::Kind;
use renar_platform_database::library::{Dating, Moment, Origin, Scope};

use crate::held::{Held, scope_of, summed};
use crate::owned::{NOT_FOUND, held, owned};
use crate::requests::{Aware, LARGEST, Named, check, offset_field, unprocessable};

fn moment_of(at: DateTime<Utc>, offset: Option<i32>) -> Moment {
    Moment {
        at,
        origin: Origin::Edited,
        ..Moment::now(offset)
    }
}

fn done(dating: Dating) -> Result<(), ApiError> {
    match dating {
        Dating::Done => Ok(()),
        Dating::NotWatched => Err(NOT_FOUND),
        Dating::Refused(why) => Err(unprocessable(why)),
    }
}

/// Dates a film's newest watch. A completed film without any gets its first here.
async fn date_film(held: &mut Held, moment: &Moment) -> Result<(), ApiError> {
    let at = (held.entry.id, Scope::Whole);
    if let Some(event) = held.work.latest_event(at).await? {
        check(moment.at)?;
        let dating = held.work.set_event_date((held.entry.id, &event), moment);
        return done(dating.await?);
    }
    if held.entry.status != Status::Completed {
        return Err(NOT_FOUND);
    }
    check(moment.at)?;
    held.work.add_first_watch(held.entry.id, moment).await?;
    held.work.refresh_last_watched(held.entry.id).await?;
    Ok(held.work.sync_rating(at).await?)
}

/// The body of `PATCH /media/{item_id}/watch-date`.
struct FirstDate {
    named: Named,
    at: DateTime<Utc>,
    offset: Option<i32>,
}

/// `PATCH /media/{item_id}/watch-date`
pub async fn first(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let mut fields = sent.fields();
    let body = FirstDate {
        named: Named::read(&mut fields, LARGEST),
        at: fields.required("watched_at", &Aware),
        offset: offset_field(&mut fields),
    };
    Fields::finish_all([path, fields])?;
    let entry = owned(&mut work, &account, id).await?;
    let scope = body.named.scope()?;
    if scope == Scope::Whole && entry.title.kind == Kind::Series {
        return Err(unprocessable("A show needs a season and an episode"));
    }
    let entry = held(&mut work, &account, entry.id).await?;
    let mut held = Held {
        work,
        account,
        entry,
    };
    let moment = moment_of(body.at, body.offset);
    match scope {
        Scope::Whole => date_film(&mut held, &moment).await?,
        Scope::Episode(season, episode) => {
            let of = (held.entry.id, (season, episode));
            if held.work.episode_watch(of.0, of.1).await?.is_none() {
                return Err(NOT_FOUND);
            }
            check(moment.at)?;
            done(held.work.set_first_watch(of, &moment).await?)?;
        }
    }
    let id = held.commit_watched(&call, scope).await?;
    summed(&call, id).await
}

/// `PATCH /media/{item_id}/rewatch-events/{event_id}/date`
pub async fn of_event(mut call: Call) -> Answer {
    let sent = call.json().await?;
    drop(call.app.signed_in(&call.asked).await?);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let event = path.required("event_id", &Whole::any());
    let mut fields = sent.fields();
    let at = fields.required("watched_at", &Aware);
    let offset = offset_field(&mut fields);
    Fields::finish_all([path, fields])?;
    let mut held = Held::take(&call, id).await?;
    let event = held.event(event).await?;
    check(at)?;
    let moment = moment_of(at, offset);
    let dating = held.work.set_event_date((held.entry.id, &event), &moment);
    done(dating.await?)?;
    let id = held.commit_watched(&call, scope_of(&event)).await?;
    summed(&call, id).await
}

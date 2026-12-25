/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.569692
+ Revised: 	2026/12/25 17:09:57.569692
*/

//! Saying where something was watched: the screen, the streaming service, or both.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Choice, Fields, Whole};
use renar_api_titles::store_service;
use renar_model_titles::Kind;
use renar_platform_database::library::{Scope, WatchPlace};

use crate::owned::{NOT_FOUND, held, number, owned};
use crate::requests::{LARGEST, Named, unprocessable};
use crate::rewatches::{Held, summed};

const UNKNOWN_SERVICE: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Unknown streaming service",
);
const SCREENS: [(&str, &str); 5] = [
    ("tv", "tv"),
    ("computer", "computer"),
    ("tablet", "tablet"),
    ("phone", "phone"),
    ("cinema", "cinema"),
];

fn read_place(fields: &mut Fields) -> WatchPlace {
    let screen = fields.optional("screen", &Choice::of(&SCREENS));
    let provider = fields.optional("provider_id", &Whole::between(1, LARGEST));
    WatchPlace {
        screen: screen.map(str::to_owned),
        provider_id: provider.map(number),
    }
}

/// A service picked from the list is stored the first time a watch names it. Called once the
/// request's own refusals are over, and with no transaction open: one the catalogue doesn't
/// list, or can't be asked about, stays unknown.
async fn store_picked(app: &App, place: &WatchPlace) {
    let Some(id) = place.provider_id else {
        return;
    };
    if let Err(trouble) = store_service(app, (id, "")).await {
        tracing::warn!("streaming service {id} isn't stored yet: {trouble:?}");
    }
}

/// Takes the entry again after a catalogue was asked, and refuses a service that isn't known.
async fn retake(call: &Call, held: Held, place: &WatchPlace) -> Result<Held, ApiError> {
    let (account, id) = (held.account, held.entry.id);
    drop(held.work);
    store_picked(&call.app, place).await;
    let mut work = call.app.database.begin().await?;
    let entry = crate::owned::held(&mut work, &account, id).await?;
    let mut held = Held {
        work,
        account,
        entry,
    };
    if let Some(id) = place.provider_id
        && held.work.stored_service(id).await?.is_none()
    {
        return Err(UNKNOWN_SERVICE);
    }
    Ok(held)
}

/// Refuses a watch that was never made: a film's, or an episode's.
async fn check_made(held: &mut Held, scope: Scope) -> Result<(), ApiError> {
    let id = held.entry.id;
    let is_made = match scope {
        Scope::Whole => held.work.latest_event((id, scope)).await?.is_some(),
        Scope::Episode(season, episode) => {
            let row = held.work.episode_watch(id, (season, episode)).await?;
            row.is_some()
        }
    };
    if is_made { Ok(()) } else { Err(NOT_FOUND) }
}

/// Writes the place on an episode's first watch and its event, or on a film's newest watch.
async fn place_watch(held: &mut Held, scope: Scope, place: &WatchPlace) -> Result<(), ApiError> {
    check_made(held, scope).await?;
    let id = held.entry.id;
    let event = match scope {
        Scope::Whole => held.work.latest_event((id, scope)).await?,
        Scope::Episode(season, episode) => {
            held.work
                .set_episode_place(id, ((season, episode), place))
                .await?;
            held.work.initial_event((id, scope)).await?
        }
    };
    if let Some(event) = event {
        held.work.set_event_place(event.id, place).await?;
    }
    Ok(())
}

/// The body of `PUT /media/{item_id}/watch-place`.
struct Wanted {
    place: WatchPlace,
    named: Named,
}

/// `PUT /media/{item_id}/watch-place`
pub async fn of_watch(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let mut fields = sent.fields();
    let body = Wanted {
        place: read_place(&mut fields),
        named: Named::read(&mut fields, LARGEST),
    };
    fields.refuse_others();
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
    check_made(&mut held, scope).await?;
    let mut held = retake(&call, held, &body.place).await?;
    place_watch(&mut held, scope, &body.place).await?;
    let id = held.commit(&call).await?;
    summed(&call, id).await
}

/// `PUT /media/{item_id}/rewatch-events/{event_id}/place`
pub async fn of_event(mut call: Call) -> Answer {
    let sent = call.json().await?;
    drop(call.app.signed_in(&call.asked).await?);
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let event = path.required("event_id", &Whole::any());
    let mut fields = sent.fields();
    let place = read_place(&mut fields);
    fields.refuse_others();
    Fields::finish_all([path, fields])?;
    let mut held = Held::take(&call, id).await?;
    let not_found = |_| NOT_FOUND;
    held.event(event).await.map_err(not_found)?;
    let mut held = retake(&call, held, &place).await?;
    let event = held.event(event).await.map_err(not_found)?;
    held.work.set_event_place(event.id, &place).await?;
    let id = held.commit(&call).await?;
    summed(&call, id).await
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:56.346850
+ Revised: 	2026/12/25 17:09:56.346850
*/

//! Changing an entry, and taking it out of the library.
//!
//! A change to an entry may ask a catalogue: for the title it is now linked to, the book's
//! edition, or a series' episodes. All that is asked before the entry is held.

mod apply;
mod relink;
mod wanted;

use axum::http::StatusCode;
use renar_api_shared::{Answer, Call, Whole, empty};
use renar_api_titles::sync_seasons;
use renar_model_library::Status;
use renar_model_titles::Kind;
use renar_platform_database::library::Moment;
use renar_platform_database::{Account, Entry};

use crate::edition::{Chosen, OTHER_BOOK, named_edition};
use crate::fitting::refuse_other_kinds;
use crate::owned::{held, owned, told};
use wanted::Changes;

/// The edition a change gives the entry: none when it says nothing of it.
async fn edition_of(
    call: &Call,
    entry: &Entry,
    changes: &Changes,
) -> Result<Option<Chosen>, renar_api_shared::ApiError> {
    if !changes.names_an_edition() {
        return Ok(None);
    }
    let by = (changes.edition_id.clone().value(), changes.isbn.as_deref());
    if by == (None, None) {
        // Any book may drop its edition, one the catalogue doesn't know too. It counts as
        // chosen, so the daily guess leaves it alone.
        return Ok(Some((None, "picked")));
    }
    if entry.title.work_id.is_none() {
        return Err(OTHER_BOOK);
    }
    named_edition(&call.app, by, entry.title.work_id.as_ref()).await
}

/// `PATCH /media/{item_id}`
pub async fn change(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let changes = Changes::read(sent.fields(), path)?;
    let mut entry = owned(&mut work, &account, id).await?;
    refuse_other_kinds(entry.title.kind, &changes.present)?;
    drop(work);
    if let Some(picked) = changes.title_id {
        entry = relink::relink(&call, &account, (entry, picked, &changes)).await?;
    }
    let edition = edition_of(&call, &entry, &changes).await?;
    if changes.status == Some(Status::Completed) && completes_a_series(&entry, &changes) {
        sync_seasons(&call.app, &entry.title, None).await?;
    }
    let moment = Moment::now(call.asked.utc_offset());
    let mut work = call.app.database.begin().await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let status_changed = apply::apply(&mut work, entry, (&changes, edition, moment)).await?;
    work.commit().await?;
    finish(&call, &account, (id, status_changed)).await
}

fn completes_a_series(entry: &Entry, changes: &Changes) -> bool {
    entry.title.kind == Kind::Series && !changes.present.contains(&"episodes_watched")
}

async fn finish(call: &Call, account: &Account, (id, status_changed): (i64, bool)) -> Answer {
    call.app.events.publish(account.id, "library_changed");
    if status_changed {
        call.app.watched(account.id).await;
    }
    let mut work = call.app.database.begin().await?;
    let entry = owned(&mut work, account, id).await?;
    told(&mut work, account, (entry, StatusCode::OK)).await
}

/// `DELETE /media/{item_id}`
pub async fn remove(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    path.finish()?;
    let entry = owned(&mut work, &account, id).await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let pictures = work.delete_entries(&[entry.id]).await?;
    work.commit().await?;
    call.app.drop_pictures(pictures).await;
    call.app.events.publish(account.id, "library_changed");
    call.app.watched(account.id).await;
    Ok(empty())
}

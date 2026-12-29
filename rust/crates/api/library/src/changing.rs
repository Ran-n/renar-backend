/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:56.346850
+ Revised: 	2026/12/29 18:33:54.002014
*/

//! Changing an entry, and taking it out of the library.
//!
//! A change to an entry may ask a catalogue: for the title it is now linked to, the book's
//! edition, or a series' episodes (`finishing.rs`). All that is asked before the entry is held.

mod apply;
mod relink;
mod wanted;

use axum::http::StatusCode;
use renar_api_shared::{Answer, Call, Whole, empty};
use renar_api_titles::{Synced, patience_ends, sync_for_an_answer};
use renar_model_library::Status;
use renar_model_titles::Kind;
use renar_platform_database::library::Moment;
use renar_platform_database::{Account, Entry, Title};

use crate::edition::{Chosen, OTHER_BOOK, named_edition};
use crate::finishing::ring;
use crate::fitting::refuse_other_kinds;
use crate::owned::{held, owned, told};
use wanted::Changes;

/// The edition of its title that a change gives the entry: none when it says nothing of it.
async fn edition_of(
    call: &Call,
    title: &Title,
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
    if title.work_id.is_none() {
        return Err(OTHER_BOOK);
    }
    named_edition(&call.app, by, title.work_id.as_ref()).await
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
    let until = patience_ends();
    let picked = match changes.title_id {
        Some(picked) => Some(relink::picked(&call.app, (&entry, picked)).await?),
        None => None,
    };
    // Before the entry moves: a change that is refused changes nothing.
    let title = picked.as_ref().unwrap_or(&entry.title);
    let edition = edition_of(&call, title, &changes).await?;
    if let Some(picked) = picked {
        entry = relink::relink((&call, until), &account, (entry, picked, &changes)).await?;
    }
    let synced = if completes_a_series(&entry, &changes) {
        sync_for_an_answer(&call.app, &entry.title, until).await?
    } else {
        Synced::Whole
    };
    let moment = Moment::now(call.asked.utc_offset());
    let mut work = call.app.database.begin().await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let applied = apply::apply(&mut work, entry, (&changes, edition, synced), &moment);
    let status_changed = applied.await?;
    work.commit().await?;
    ring(&call.app, synced);
    finish(&call, &account, (id, status_changed)).await
}

fn completes_a_series(entry: &Entry, changes: &Changes) -> bool {
    changes.status == Some(Status::Completed)
        && entry.title.kind == Kind::Series
        && !changes.present.contains(&"episodes_watched")
}

async fn finish(call: &Call, account: &Account, (id, status_changed): (i64, bool)) -> Answer {
    call.app.events.publish(account.id, "library_changed");
    if status_changed {
        call.app.watched(account.id);
    }
    let mut work = call.app.database.begin().await?;
    let entry = owned(&mut work, account, id).await?;
    told((&mut work, &call.asked), account, (entry, StatusCode::OK)).await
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
    call.app.watched(account.id);
    Ok(empty())
}

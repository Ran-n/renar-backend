/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.802891
+ Revised: 	2026/12/27 23:59:15.927422
*/

//! Adding a title to a library.
//!
//! The catalogues are asked before anything of the entry is written, and never while a transaction
//! is open: first what tells the title apart, then its episodes or its editions. The title is
//! marked as seen in between, so the cleanup leaves it alone.

mod title;
mod wanted;

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, App, Call};
use renar_api_titles::{Synced, hold_title, pages_total, patience_ends, sync_for_an_answer};
use renar_model_library::{Status, finished};
use renar_model_titles::Kind;
use renar_platform_database::{Account, Entry, Moment, NewEntry, Origin, Scope, Title, Work};

use crate::edition::{Chosen, named_edition, usual_edition};
use crate::finishing::{leave_the_rest, ring};
use crate::owned::{NOT_FOUND, told};
use title::title_to_add;
use wanted::Wanted;

const HAS_IT: ApiError = ApiError::Refused(StatusCode::CONFLICT, "You already saved this title");

/// The entry the request asks for. Finishing a book means having read all of it, by its own count
/// and by its edition's.
fn entry_of(
    wanted: &Wanted,
    (account, title): (&Account, &Title),
    edition: Option<&(Option<renar_platform_database::StoredEdition>, &'static str)>,
) -> NewEntry {
    let stored = edition.and_then(|(stored, _)| stored.as_ref());
    let mut pages_read = wanted.pages_read;
    if wanted.status == Status::Completed {
        let edition_pages = stored.and_then(|edition| edition.page_count);
        for edition_pages in [None, edition_pages] {
            let total = pages_total((wanted.edition_pages, edition_pages, title.page_count));
            pages_read = finished(pages_read, total);
        }
    }
    let is_watch = matches!(wanted.status, Status::Watching | Status::Completed);
    NewEntry {
        user_id: account.id,
        title_id: title.id,
        status: wanted.status,
        url: wanted.url.clone(),
        notes: wanted.notes.clone(),
        current_season: wanted.current_season,
        current_episode: wanted.current_episode,
        episodes_watched: wanted.episodes_watched,
        pages_read,
        edition_pages: wanted.edition_pages,
        edition_id: stored.map(|edition| edition.id),
        edition_source: edition.map(|(_, source)| *source),
        is_favorite: wanted.is_favorite,
        last_watched_at: is_watch.then(Utc::now),
    }
}

/// Notes the watch that adding a title means: a film or a book that was begun or finished, or every
/// episode of a finished series. Then the grade.
async fn note_watch(
    work: &mut Work,
    wanted: &Wanted,
    (entry, moment, synced): (&Entry, Moment, Synced),
) -> Result<(), ApiError> {
    let is_whole = entry.title.kind != Kind::Series;
    if is_whole && matches!(wanted.status, Status::Watching | Status::Completed) {
        work.add_first_watch(entry.id, &moment).await?;
    }
    if wanted.completes_a_series() {
        leave_the_rest(work, (entry, &moment), synced).await?;
        let shown = work.shown_list(entry.title.id).await?;
        if !shown.is_empty() {
            let moment = Moment {
                origin: Origin::Bulk,
                ..moment
            };
            work.mark_episodes(entry.id, (&shown, &moment)).await?;
            work.follow_watches(entry).await?;
        }
    }
    if wanted.rating.is_some() {
        work.grade((entry.id, Scope::Whole), wanted.rating).await?;
    }
    Ok(())
}

/// Makes the entry with all that belongs to it, or nothing.
async fn make(
    app: &App,
    (account, wanted, moment): (&Account, &Wanted, Moment),
    (title, edition, synced): (i32, Option<Chosen>, Synced),
) -> Result<i32, ApiError> {
    let mut work = app.database.begin().await?;
    let title = hold_title(&mut work, title).await?;
    let edition = match edition {
        Some((Some(edition), source)) => {
            let stored = work.store_edition(title.id, &edition).await?;
            Some((Some(stored), source))
        }
        Some((None, source)) => Some((None, source)),
        None => None,
    };
    let new = entry_of(wanted, (account, &title), edition.as_ref());
    let id = work.add_entry(&new).await?.ok_or(HAS_IT)?;
    let entry = work.entry(id.into()).await?.ok_or(NOT_FOUND)?;
    note_watch(&mut work, wanted, (&entry, moment, synced)).await?;
    work.commit().await?;
    Ok(id)
}

/// `POST /media`
pub async fn add(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let app = &call.app;
    let (work, account) = app.signed_in(&call.asked).await?;
    drop(work);
    let wanted = Wanted::read(sent.fields())?;
    let named = title::named(app, &wanted).await?;
    let work_id = named.as_ref().and_then(|title| title.work_id.as_ref());
    let by = (wanted.edition_id, wanted.isbn.as_deref());
    let picked = named_edition(app, by, work_id).await?;
    let until = patience_ends();
    let title = title_to_add((app, until), &account, (&wanted, named)).await?;
    let synced = if wanted.completes_a_series() {
        sync_for_an_answer(app, &title, until).await?
    } else {
        Synced::Whole
    };
    let language = wanted.language.as_deref().unwrap_or(&account.language);
    let edition = match picked {
        Some(picked) => Some(picked),
        None => usual_edition(app, &title, language).await,
    };
    let moment = Moment::now(call.asked.utc_offset());
    let id = make(
        app,
        (&account, &wanted, moment),
        (title.id, edition, synced),
    )
    .await?;
    ring(app, synced);
    app.events.publish(account.id, "library_changed");
    app.watched(account.id);
    let mut work = app.database.begin().await?;
    let entry = work.entry(id.into()).await?.ok_or(NOT_FOUND)?;
    told(&mut work, &account, (entry, StatusCode::CREATED)).await
}

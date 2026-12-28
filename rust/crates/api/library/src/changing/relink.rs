/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.064367
+ Revised: 	2026/12/28 13:19:16.155936
*/

//! Moving an entry that no catalogue knows onto the catalogue's title its owner picked: the way
//! out for what an import couldn't match.

use std::time::Instant;

use axum::http::StatusCode;
use renar_api_shared::{ApiError, App, Call};
use renar_api_titles::{details_in_time, hold_title, store_details};
use renar_model_titles::Kind;
use renar_platform_database::{Account, Entry, Title, Work};

use super::wanted::Changes;
use crate::edition::{Chosen, usual_edition};
use crate::owned::{held, owned};

const LINKED: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Entry is already linked to a catalog title",
);
const NO_MATCH: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "That title is not a catalog match for this entry",
);
const HAS_IT: ApiError = ApiError::Refused(
    StatusCode::CONFLICT,
    "You already have this title tracked in your library under that catalog match",
);

/// A catalogue knows a film or series by its number, a book by its work.
fn is_match(title: &Title) -> bool {
    match title.kind {
        Kind::Book => title.work_id.is_some(),
        _ => title.tmdb_id.is_some(),
    }
}

/// The picked title, held, if the entry may move onto it.
async fn picked_title(work: &mut Work, (entry, picked): (&Entry, i32)) -> Result<Title, ApiError> {
    if entry.title.tmdb_id.is_some() || entry.title.work_id.is_some() {
        return Err(LINKED);
    }
    let picked = hold_title(work, picked).await?;
    if picked.kind != entry.title.kind || !is_match(&picked) {
        return Err(NO_MATCH);
    }
    let other = work.entry_of(entry.user_id, picked.id).await?;
    let Some(other) = other else {
        return Ok(picked);
    };
    let other = work.entry(other.into()).await?;
    let name = other.map(|other| other.title.title).unwrap_or_default();
    let reason = format!(
        "You already have {} tracked in your library under that catalog match \u{2014} remove one \
         of the two duplicate entries instead of relinking.",
        renar_model_library::quoted(&name)
    );
    Err(ApiError::Explained(StatusCode::CONFLICT, reason))
}

/// The title that a request picked for an entry.
///
/// # Errors
///
/// When the entry can't move onto it.
pub async fn picked(app: &App, (entry, picked): (&Entry, i32)) -> Result<Title, ApiError> {
    let mut work = app.database.begin().await?;
    picked_title(&mut work, (entry, picked)).await
}

/// Holds what the move writes, in the order that everybody does: the account, and then both titles, since
/// a grade goes from one to the other.
async fn hold_both(work: &mut Work, (entry, picked): (&Entry, i32)) -> Result<(), ApiError> {
    work.lock_account(entry.user_id).await?;
    let picked = work.resolve_title(picked).await?;
    let picked = picked.map(|title| title.id);
    let both: Vec<i32> = picked.into_iter().chain([entry.title.id]).collect();
    work.lock_titles(&both).await?;
    Ok(())
}

async fn guess(app: &App, account: &Account, title: &Title) -> Option<Chosen> {
    if title.kind != Kind::Book {
        return None;
    }
    usual_edition(app, title, &account.language).await
}

/// Moves the entry to the title that was [`picked`], with its details as the catalogue has them now, if it
/// says them in time. A book that the request names no edition for gets a guess, as one that is added does.
pub async fn relink(
    (call, until): (&Call, Instant),
    account: &Account,
    (entry, title, changes): (Entry, Title, &Changes),
) -> Result<Entry, ApiError> {
    let app = &call.app;
    let picked = title.id;
    let details = match title.tmdb_id.filter(|_| title.kind != Kind::Book) {
        Some(number) => details_in_time(app, (title.kind, number), until).await,
        None => None,
    };
    let edition = if changes.names_an_edition() {
        None
    } else {
        guess(app, account, &title).await
    };
    let mut work = app.database.begin().await?;
    let entry = held(&mut work, account, entry.id).await?;
    hold_both(&mut work, (&entry, picked)).await?;
    let title = picked_title(&mut work, (&entry, picked)).await?;
    if !work.move_entry(entry.id, title.id).await? {
        return Err(HAS_IT);
    }
    if let Some(details) = &details {
        store_details(&mut work, &title, details).await?;
    }
    if let Some(edition) = edition {
        work.choose_edition(entry.id, (title.id, edition)).await?;
    }
    work.commit().await?;
    let mut work = app.database.begin().await?;
    owned(&mut work, account, entry.id.into()).await
}

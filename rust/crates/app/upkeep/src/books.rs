/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:26.921642
+ Revised: 	2026/12/28 04:41:26.771173
*/

//! Finding an edition for the books that were added while the book catalogue was away.

use renar_api_shared::App;
use renar_api_titles::{Chosen, edition_of_work, usual_edition};
use renar_platform_database::Failure;
use renar_platform_database::upkeep::WaitingBook;

use crate::run::{Done, Failed};

const MOST_BOOKS: i64 = 200;

/// The edition an import named for the book, else the one its reader most likely has. None while
/// the catalogue doesn't answer.
async fn edition_for(app: &App, book: &WaitingBook) -> Option<Chosen> {
    if let Some(wanted) = &book.wanted {
        let found = edition_of_work(app, wanted, &book.work_id).await;
        let found = found.inspect_err(|_| {
            tracing::warn!("an imported edition still waits for Open Library");
        });
        if let Some(edition) = found.ok()? {
            return Some((Some(edition), "picked"));
        }
    }
    usual_edition(app, &book.work_id, &book.language).await
}

/// Keeps what was found. None is kept too, so nobody looks again. An entry that went to another title
/// meanwhile waits for the next run.
async fn settle(app: &App, book: &WaitingBook, (edition, source): Chosen) -> Result<(), Failure> {
    let mut work = app.database.begin().await?;
    // The entry before the title, as everywhere.
    let entry = work.lock_entry(book.entry).await?;
    if entry.is_none_or(|entry| entry.title.id != book.title)
        || work.lock_title(book.title).await?.is_none()
    {
        return Ok(());
    }
    let stored = match edition {
        Some(edition) => Some(work.store_edition(book.title, &edition).await?.id),
        None => None,
    };
    work.settle_edition(book.entry, (stored, source)).await?;
    work.commit().await
}

/// Goes through the books that wait, the oldest first, until the catalogue fails: the rest wait
/// for the next run. One that can't be written keeps no other, but the run counts as failed.
pub async fn guess_editions(app: App) -> Done {
    let waiting = app
        .database
        .begin()
        .await?
        .waiting_books(MOST_BOOKS)
        .await?;
    let (mut done, mut failed) = (0, Vec::new());
    for book in &waiting {
        let Some(chosen) = edition_for(&app, book).await else {
            break;
        };
        let Err(failure) = settle(&app, book, chosen).await else {
            done += 1;
            continue;
        };
        app.database.heal(&failure);
        let entry = book.entry;
        tracing::error!("the edition of entry id={entry} can't be kept: {failure}");
        if !app.database.answers().await {
            return Err(failure.into());
        }
        failed.push(entry);
    }
    if !failed.is_empty() {
        let text = format!("entries without their edition: {failed:?}; {done} guessed");
        return Err(Failed::Told(text));
    }
    Ok(format!("{done} editions guessed"))
}

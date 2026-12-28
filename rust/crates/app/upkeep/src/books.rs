/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:26.921642
+ Revised: 	2026/12/28 13:19:18.004557
*/

//! Finding an edition for the books that were added while the book catalogue was away.

use renar_api_shared::App;
use renar_api_titles::{Chosen, edition_of_work, usual_edition};
use renar_platform_database::Failure;
use renar_platform_database::upkeep::WaitingBook;

use crate::run::{Done, Failed};

const MOST_BOOKS: i64 = 200;
/// After so many failures of a catalogue one after the other, a run asks it nothing more.
pub(crate) const MOST_IN_A_ROW: usize = 3;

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

/// Has a book that failed wait behind all the others: it would be among the first of every run otherwise.
async fn put_off(app: &App, book: &WaitingBook) {
    let entry = book.entry;
    let noted = async {
        let mut work = app.database.begin().await?;
        work.put_off_book(entry).await?;
        work.commit().await
    };
    if let Err(failure) = noted.await {
        app.database.heal(&failure);
        tracing::error!("entry id={entry} can't be put behind the other books: {failure}");
    }
}

/// What became of the books of a run.
#[derive(Default)]
struct Count {
    done: usize,
    /// Those the catalogue failed on.
    put_off: usize,
    /// How many of them came one after the other.
    in_a_row: usize,
    /// The entries whose edition can't be written.
    failed: Vec<i32>,
}

impl Count {
    /// Finds and keeps the edition of one book.
    ///
    /// # Errors
    ///
    /// When the database doesn't answer at all.
    async fn guess(&mut self, app: &App, book: &WaitingBook) -> Result<(), Failure> {
        let Some(chosen) = edition_for(app, book).await else {
            self.put_off += 1;
            self.in_a_row += 1;
            put_off(app, book).await;
            return Ok(());
        };
        self.in_a_row = 0;
        let Err(failure) = settle(app, book, chosen).await else {
            self.done += 1;
            return Ok(());
        };
        app.database.heal(&failure);
        let entry = book.entry;
        tracing::error!("the edition of entry id={entry} can't be kept: {failure}");
        if !app.database.answers().await {
            return Err(failure);
        }
        put_off(app, book).await;
        self.failed.push(entry);
        Ok(())
    }

    fn told(self) -> Done {
        let Self {
            done,
            put_off,
            failed,
            ..
        } = self;
        if !failed.is_empty() {
            let text = format!("entries without their edition: {failed:?}; {done} guessed");
            return Err(Failed::Told(text));
        }
        let more = match put_off {
            0 => String::new(),
            put_off => format!(", {put_off} put off"),
        };
        Ok(format!("{done} editions guessed{more}"))
    }
}

/// Goes through the books that wait, the oldest first. One that the catalogue fails on is put off and
/// keeps no other; after a few in a row the catalogue is away, and the rest wait for the next run. One
/// that can't be written keeps no other either, but the run counts as failed.
pub async fn guess_editions(app: App) -> Done {
    let waiting = app
        .database
        .begin()
        .await?
        .waiting_books(MOST_BOOKS)
        .await?;
    let mut count = Count::default();
    for book in &waiting {
        count.guess(&app, book).await?;
        if count.in_a_row == MOST_IN_A_ROW {
            tracing::warn!("Open Library failed on {MOST_IN_A_ROW} books in a row: the rest wait");
            break;
        }
    }
    count.told()
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.665289
+ Revised: 	2026/12/28 10:02:09.660349
*/

//! The library. Each row of the file finds the entry it is about, or becomes a new one with the
//! date it was added. An entry that was there is filled where it is empty and gets the watches it
//! lacks.
//!
//! Each row is a transaction, which leaves its entry right whatever becomes of the import after it.
//! It puts two statuses right. A completed series that goes on is being watched: the app
//! never keeps it otherwise. And an entry with every episode watched is caught up, unless its
//! owner dropped or paused it.

mod entry;
mod settling;

use chrono::{DateTime, Utc};
use renar_model_library::Status;
use renar_platform_database::library::Kept;
use renar_platform_database::{Entry, Work};
use serde_json::Value;

use super::index::Index;
use super::pictures::Slots;
use super::refs::TitleRef;
use super::watches::{self, Added};
use super::{Import, editions};
use crate::refusal::Refusal;
use crate::rows::Rows;
use crate::tally::Tally;
use crate::values::{Row, happened, is_something, link, rating, status, title_name};
use entry::Opened;

/// The statuses of one entry that are read. A real library has a row for each change, far fewer.
const MOST_STATUSES: usize = 500;

/// The import of a library while it runs.
struct Library<'a, 'b> {
    import: &'a mut Import<'b>,
    index: Index,
    dropped: Tally,
}

/// A row, read into what its entry needs.
struct Item {
    row: Row,
    named: TitleRef,
    status: Status,
    name: String,
    rating: Option<i32>,
    url: Option<String>,
}

/// What a row did to its entry.
struct Change {
    is_new: bool,
    is_filled: bool,
    added: Added,
}

/// The statuses an entry had, the oldest first; a file has them the other way round. One without
/// a date that can be read, or with one still to come, is kept without.
fn history(row: &Row, status_now: Status) -> Vec<(Status, Option<DateTime<Utc>>)> {
    let given = row.get("status_history").and_then(Value::as_array);
    let given = given.into_iter().flatten().take(MOST_STATUSES);
    let read = given.filter_map(|one| {
        let found = status(one.get("status"));
        if found.is_none() {
            tracing::info!("a status of an import is unknown: skipped");
        }
        Some((found?, happened(one.get("changed_at"))))
    });
    let mut rows: Vec<_> = read.collect();
    rows.reverse();
    if rows.is_empty() {
        rows.push((status_now, None));
    }
    rows
}

impl Library<'_, '_> {
    fn skip(&mut self, reason: &str) {
        self.dropped.drop_one(reason);
        self.import.summary.library_skipped += 1;
    }

    fn url(&mut self, row: &Row) -> Option<String> {
        let url = link(row.get("url"));
        if url.is_none() && is_something(row.get("url")) {
            self.dropped
                .drop_one("links that aren't text or are too long");
        }
        url
    }

    /// Reads a row. None, and counted, when it names no title that can be used.
    fn item(&mut self, row: Row) -> Option<Item> {
        let Some((named, status)) = TitleRef::of(&row).zip(status(row.get("status"))) else {
            self.skip("rows without a known media type and status");
            return None;
        };
        let name = title_name(row.get("title"));
        if name.is_empty() && !named.has_id() {
            self.skip("rows with neither a title nor a usable ref");
            return None;
        }
        let rating = watches::rating_of(&row, &mut self.dropped);
        let url = self.url(&row);
        Some(Item {
            row,
            named,
            status,
            name,
            rating,
            url,
        })
    }

    /// Imports a row, and gives the entry it went into.
    async fn import(&mut self, row: Row) -> Result<Option<(i32, Item)>, Refusal> {
        let Some(item) = self.item(row) else {
            return Ok(None);
        };
        self.import.know_services(&item.row).await?;
        let Some(opened) = self.open(&item).await? else {
            return Ok(None);
        };
        let Opened {
            mut work,
            entry,
            is_new,
        } = opened;
        let is_filled = !is_new && self.fill(&mut work, (&entry, &item)).await?;
        let target = (entry.id, &item.row);
        let added = watches::restore(self.import, &mut work, (target, &mut self.dropped)).await?;
        let mut change = Change {
            is_new,
            is_filled,
            added,
        };
        let is_mended = settling::settle(&mut work, (&entry, &item), &change).await?;
        work.commit().await?;
        let edition = (&entry, &item.row);
        let has_edition = editions::restore(self.import, edition, &mut self.dropped).await;
        change.is_filled |= is_mended || matches!(has_edition, Ok(true));
        self.count(&change);
        has_edition?;
        Ok(Some((entry.id, item)))
    }

    async fn import_all(&mut self, (rows, slots): (&mut Rows, &mut Slots)) -> Result<(), Refusal> {
        let mut done = 0;
        while let Some(row) = rows.read()? {
            done += 1;
            if done % 50 == 0 {
                self.import.reporter.done(done);
            }
            if let Some((entry, item)) = self.import(row).await? {
                slots.add_entry(entry, (item.named.kind, &item.row));
            }
        }
        Ok(())
    }

    /// Counts what became of an entry: one that was there was updated if anything in it was.
    fn count(&mut self, change: &Change) {
        let added = change.added;
        self.import.summary.episodes += added.episodes;
        if change.is_new {
            return;
        }
        if change.is_filled || added.is_any() {
            self.import.summary.library_updated += 1;
        } else {
            self.import.summary.library_skipped += 1;
        }
    }

    /// Fills an entry that was there where it is empty. Whether anything was.
    async fn fill(
        &mut self,
        work: &mut Work,
        (entry, item): (&Entry, &Item),
    ) -> Result<bool, Refusal> {
        let mut kept = Kept::of(entry);
        self.fill_kept(&mut kept, item);
        work.save_entry(entry, &kept).await?;
        let grade = rating(item.row.get("rating")).filter(|_| entry.rating.is_none());
        let is_graded = match grade {
            Some(grade) => {
                // The grade writes the title, and the account comes before that.
                work.lock_account(self.import.user).await?;
                work.fill_rating(entry.id, grade).await?
            }
            None => false,
        };
        Ok(is_graded || kept != Kept::of(entry))
    }
}

/// Tells the index which titles the file names, and begins it again. A long one is read a part at a time,
/// so that others get their turn.
async fn look_through(rows: &mut Rows, index: &mut Index) -> Result<(), Refusal> {
    let mut read = 0;
    while let Some(row) = rows.read()? {
        if let Some(named) = TitleRef::of(&row) {
            index.expect(&named, &title_name(row.get("title")));
        }
        read += 1;
        if read % 100 == 0 {
            tokio::task::yield_now().await;
        }
    }
    rows.rewind()
}

/// Restores the library, and notes the pictures its rows name.
pub async fn restore(
    import: &mut Import<'_>,
    (rows, slots): (&mut Rows, &mut Slots),
) -> Result<(), Refusal> {
    import.reporter.stage("Importing library", rows.count());
    let entries = import.begin().await?.library_index(import.user).await?;
    let mut index = Index::of(&entries);
    look_through(rows, &mut index).await?;
    let mut library = Library {
        import,
        index,
        dropped: Tally::default(),
    };
    let read = library.import_all((rows, slots)).await;
    library.dropped.log(library.import.user, "library");
    read
}

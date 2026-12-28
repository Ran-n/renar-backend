/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.700882
+ Revised: 	2026/12/28 10:02:09.699691
*/

//! The entry of a row: the one that is there, or a new one.

use renar_model_titles::Kind;
use renar_platform_database::library::Kept;
use renar_platform_database::transfers::Restored;
use renar_platform_database::{Entry, Failure, NewEntry, Title, Work};

use super::super::books;
use super::{Item, Library, history};
use crate::refusal::Refusal;
use crate::values::{LONGEST_NOTES, past, text};

/// An entry held in a transaction, for its row to go into.
pub(super) struct Opened {
    pub work: Work,
    pub entry: Entry,
    pub is_new: bool,
}

fn notes(item: &Item) -> Option<String> {
    Some(text(item.row.get("notes"), LONGEST_NOTES)).filter(|notes| !notes.is_empty())
}

fn is_favorite(item: &Item) -> bool {
    item.row.get("is_favorite") == Some(&serde_json::Value::Bool(true))
}

impl Library<'_, '_> {
    /// Finds or makes the entry of a row. None, and counted, when there is none to be had.
    pub(super) async fn open(&mut self, item: &Item) -> Result<Option<Opened>, Refusal> {
        if let Some(entry) = self.index.find(&item.named, &item.name) {
            let work = self.import.begin().await?;
            return self.there((work, entry)).await;
        }
        let named = (&item.row, &item.named, item.name.clone());
        let title = self.import.title_of(named, &mut self.dropped).await?;
        let Some(prepared) = title else {
            self.skip("books whose work Open Library no longer has and that have no title");
            return Ok(None);
        };
        let mut work = self.import.begin().await?;
        // A new entry writes its account, which comes before its title.
        work.lock_account(self.import.user).await?;
        let title = prepared.title(&mut work).await?;
        // A work that was joined to another leads to a book its reader may have already.
        if let Some(entry) = self.index.of_title(title.id) {
            return self.there_after_all((work, entry)).await;
        }
        self.make(work, (item, &title)).await
    }

    /// An entry that was there, unless its owner deleted it meanwhile.
    async fn there(&mut self, (mut work, entry): (Work, i32)) -> Result<Option<Opened>, Refusal> {
        let Some(entry) = work.lock_entry(entry).await? else {
            tracing::info!("library entry id={entry} deleted during import; skipping its row");
            self.import.summary.library_skipped += 1;
            return Ok(None);
        };
        self.index.claim(entry.id);
        Ok(Some(Opened {
            work,
            entry,
            is_new: false,
        }))
    }

    /// The same once the account and the title are held. An entry comes before those, so they are let go.
    async fn there_after_all(
        &mut self,
        (work, entry): (Work, i32),
    ) -> Result<Option<Opened>, Refusal> {
        work.commit().await?;
        let work = self.import.begin().await?;
        self.there((work, entry)).await
    }

    fn new_entry(&mut self, (item, title): (&Item, &Title)) -> NewEntry {
        let (pages_read, edition_pages) = if item.named.kind == Kind::Book {
            books::progress(&item.row, &mut self.dropped)
        } else {
            (0, None)
        };
        NewEntry {
            user_id: self.import.user,
            title_id: title.id,
            status: item.status,
            url: item.url.clone(),
            notes: notes(item),
            pages_read,
            edition_pages,
            is_favorite: is_favorite(item),
            ..NewEntry::default()
        }
    }

    /// Makes an entry. When its owner added the title in the app at the same time, theirs is
    /// filled like any other that was there.
    async fn make(
        &mut self,
        mut work: Work,
        (item, title): (&Item, &Title),
    ) -> Result<Option<Opened>, Refusal> {
        let restored = Restored {
            rating: item.rating,
            added_at: past(item.row.get("added_at")),
        };
        let new = self.new_entry((item, title));
        let entry = match work.restore_entry(&new, &restored).await {
            Ok(Some(entry)) => entry,
            Ok(None) => return self.theirs((work, title)).await,
            Err(failure) if failure.is_conflict() => {
                drop(work);
                return self.refused((title, &failure)).await;
            }
            Err(failure) => return Err(failure.into()),
        };
        let history = history(&item.row, item.status);
        work.replace_history(entry, &history).await?;
        self.index.add(entry, title);
        self.import.summary.library_entries += 1;
        let made = work.lock_entry(entry).await?;
        Ok(made.map(|entry| Opened {
            work,
            entry,
            is_new: true,
        }))
    }

    /// Leaves out a row that a rule of the database refused. The rest of the file is still good.
    async fn refused(
        &mut self,
        (title, failure): (&Title, &Failure),
    ) -> Result<Option<Opened>, Refusal> {
        // Whether the account is what was missing.
        self.import.begin().await?;
        tracing::warn!("a library row was refused by a constraint and left out: {failure}");
        // What was written of its title went with the row.
        if let Some(number) = title.tmdb_id {
            self.import.asked.remove(&(title.kind, number));
        }
        self.skip("rows the database refused on a constraint");
        Ok(None)
    }

    async fn theirs(
        &mut self,
        (mut work, title): (Work, &Title),
    ) -> Result<Option<Opened>, Refusal> {
        let Some(entry) = work.entry_of(self.import.user, title.id).await? else {
            tracing::warn!("an entry made during an import is gone again");
            self.skip("rows lost to a same-title race with no entry to reconcile into");
            return Ok(None);
        };
        self.index.add(entry, title);
        self.there_after_all((work, entry)).await
    }

    /// What an entry that was there lacks and its row has.
    pub(super) fn fill_kept(&mut self, kept: &mut Kept, item: &Item) {
        kept.is_favorite |= is_favorite(item);
        let is_empty = |text: &Option<String>| text.as_deref().unwrap_or_default().is_empty();
        if is_empty(&kept.notes) {
            kept.notes = notes(item).or_else(|| kept.notes.take());
        }
        if is_empty(&kept.url) {
            kept.url = item.url.clone().or_else(|| kept.url.take());
        }
        if item.named.kind == Kind::Book {
            books::fill(kept, &item.row, &mut self.dropped);
        }
    }
}

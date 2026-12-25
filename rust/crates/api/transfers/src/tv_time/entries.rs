/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.552475
+ Revised: 	2026/12/25 19:45:13.118280
*/

//! The entry of a series or film of an export: the one that is there, or a new one.

use renar_model_library::Status;
use renar_platform_database::library::Kept;
use renar_platform_database::transfers::Restored;
use renar_platform_database::{
    Entry, Fill, Identity, NewEntry, NewEpisode, Title, TitleSpec, Work,
};

use super::Import;
use super::known::Names;
use crate::refusal::Refusal;

/// What an entry that is there takes from an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// The favourite and the grade. How TV Time says someone stands with a series is a guess,
    /// next to what they said here themselves.
    Marks,
    /// That it was watched, which is no guess.
    Watched,
}

/// A series or film of an export, matched with the catalogues.
#[derive(Debug, Clone)]
pub struct Row {
    pub spec: TitleSpec,
    /// The key of its name in the export.
    pub key: String,
    pub status: Status,
    pub is_favorite: bool,
    pub rating: Option<i32>,
    /// Its episodes, for a series only `TheTVDB` knows.
    pub episodes: Vec<NewEpisode>,
    pub takes: Takes,
}

/// What became of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub entry: i32,
    pub is_new: bool,
    pub is_changed: bool,
    /// Another row of the export is the same title, and was counted.
    pub is_twice: bool,
}

fn has_no_number(title: &Title) -> bool {
    title.tmdb_id.is_none()
}

impl Row {
    fn new_entry(&self, user: i32, title: i32) -> NewEntry {
        NewEntry {
            user_id: user,
            title_id: title,
            status: self.status,
            is_favorite: self.is_favorite,
            ..NewEntry::default()
        }
    }

    /// The number its title goes by, if it has one.
    const fn number(&self) -> Option<Identity<'_>> {
        match (self.spec.tmdb_id, self.spec.tvdb_id) {
            (Some(number), _) => Some(Identity::Tmdb(number)),
            (None, Some(number)) => Some(Identity::Tvdb(number)),
            (None, None) => None,
        }
    }

    fn fill(&self) -> Fill {
        Fill {
            title: Some(self.spec.title.clone()),
            poster_url: self.spec.poster_url.clone(),
            runtime_minutes: self.spec.runtime_minutes,
            total_episodes: self.spec.total_episodes,
        }
    }

    /// Gives the title of an entry the number the row knows it by, if it had none, and the
    /// episodes only `TheTVDB` has. That may join it to another title. Gives the pictures that
    /// nothing shows after that.
    async fn number_title(&self, work: &mut Work, title: i32) -> Result<Vec<i32>, Refusal> {
        let Some(title) = work.lock_title(title).await? else {
            return Ok(Vec::new());
        };
        let gone = match self.number() {
            Some(number) => work.claim_number(&title, number, &self.fill()).await?,
            None => Vec::new(),
        };
        let title = work.title(title.id).await?.filter(has_no_number);
        if let Some(title) = title.filter(|_| !self.episodes.is_empty()) {
            work.store_episodes(title.id, &self.episodes).await?;
        }
        Ok(gone)
    }

    /// The entry of the title the row's number leads to.
    async fn surviving(&self, work: &mut Work, user: i32) -> Result<Option<Entry>, Refusal> {
        let identity = self.spec.identity();
        let Some(title) = work.find_title(self.spec.kind, identity).await? else {
            return Ok(None);
        };
        match work.entry_of(user, title.id).await? {
            Some(entry) => Ok(work.lock_entry(entry).await?),
            None => Ok(None),
        }
    }

    /// Puts what the row has into an entry. Whether that changed it.
    async fn put_into(&self, work: &mut Work, entry: &Entry) -> Result<bool, Refusal> {
        let mut kept = Kept::of(entry);
        let mut is_graded = false;
        match self.takes {
            Takes::Marks => {
                kept.is_favorite |= self.is_favorite;
                if let Some(rating) = self.rating {
                    is_graded = work.fill_rating(entry.id, rating).await?;
                }
            }
            Takes::Watched if self.status == Status::Completed => kept.status = self.status,
            Takes::Watched => {}
        }
        work.save_entry(entry, &kept).await?;
        // An import doesn't know when a status came to be.
        work.date_latest_status(entry.id, None).await?;
        Ok(is_graded || kept != Kept::of(entry))
    }
}

impl Import<'_> {
    /// Finds or makes the entry of a row and puts into it what the row has. None when the entry
    /// went away meanwhile.
    pub async fn put(&self, row: &Row) -> Result<Option<Outcome>, Refusal> {
        let names = Names {
            kind: row.spec.kind,
            tmdb_id: row.spec.tmdb_id,
            tvdb_id: row.spec.tvdb_id,
            key: &row.key,
        };
        if let Some(entry) = self.known.find(names) {
            return self.fill(row, entry).await;
        }
        self.make(row).await
    }

    async fn make(&self, row: &Row) -> Result<Option<Outcome>, Refusal> {
        let mut work = self.begin().await?;
        let title = work.find_or_create_title(&row.spec).await?;
        let new = row.new_entry(self.user, title.id);
        let restored = Restored {
            rating: row.rating,
            added_at: None,
        };
        let Some(entry) = work.restore_entry(&new, &restored).await? else {
            let theirs = work.entry_of(self.user, title.id).await?;
            drop(work);
            let Some(theirs) = theirs else {
                return Ok(None);
            };
            let filled = self.fill(row, theirs).await?;
            return Ok(filled.map(|outcome| Outcome {
                is_twice: true,
                ..outcome
            }));
        };
        work.date_latest_status(entry, None).await?;
        if has_no_number(&title) && !row.episodes.is_empty() {
            work.store_episodes(title.id, &row.episodes).await?;
        }
        work.commit().await?;
        Ok(Some(Outcome {
            entry,
            is_new: true,
            is_changed: false,
            is_twice: false,
        }))
    }

    async fn fill(&self, row: &Row, entry: i32) -> Result<Option<Outcome>, Refusal> {
        let mut work = self.begin().await?;
        let Some(there) = work.entry(entry.into()).await? else {
            return Ok(None);
        };
        let gone = if has_no_number(&there.title) {
            row.number_title(&mut work, there.title.id).await?
        } else {
            Vec::new()
        };
        // The title may have been joined to one its owner has an entry of too: that one stays.
        let entry = match work.lock_entry(entry).await? {
            Some(entry) => Some(entry),
            None => row.surviving(&mut work, self.user).await?,
        };
        let Some(entry) = entry else {
            return Ok(None);
        };
        let is_changed = row.put_into(&mut work, &entry).await?;
        work.commit().await?;
        self.app.drop_pictures(gone).await;
        Ok(Some(Outcome {
            entry: entry.id,
            is_new: false,
            is_changed,
            is_twice: false,
        }))
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.552475
+ Revised: 	2026/12/28 13:19:17.024953
*/

//! The entry of a series or film of an export: the one that is there, or a new one.

use renar_api_shared::patiently;
use renar_model_library::Status;
use renar_platform_database::library::{Kept, Moment, Scope};
use renar_platform_database::transfers::Restored;
use renar_platform_database::{
    Adopts, Entry, Fill, Identity, NewEntry, NewEpisode, Title, TitleSpec, Work,
};

use super::Import;
use super::known::{ByName, Names};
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
    /// The number the export has for it at `TheTVDB`. The spec has it only when that is known to be
    /// this title's.
    pub tvdb_id: Option<i32>,
    /// The key of its name in the export.
    pub key: String,
    /// What leads from that name to an entry that is there.
    pub by_name: ByName,
    pub status: Status,
    pub is_favorite: bool,
    pub rating: Option<i32>,
    /// Its episodes, for a series only `TheTVDB` knows. None for any other.
    pub episodes: Option<Vec<NewEpisode>>,
    pub takes: Takes,
    /// When a film was watched, if it was.
    pub watched: Option<Moment>,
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

    /// The number the row has for a title that has none that counts for as much.
    fn number_for(&self, title: &Title) -> Option<Identity<'_>> {
        self.number().filter(|number| {
            title.tmdb_id.is_none()
                && (title.tvdb_id.is_none() || matches!(number, Identity::Tmdb(_)))
        })
    }

    /// Whether a title may be given the row's number: nobody else uses it, and it goes by no other
    /// number than the row's. The caller holds it.
    async fn may_number(
        &self,
        work: &mut Work,
        (user, title): (i32, &Title),
    ) -> Result<bool, Refusal> {
        let is_same = title.tvdb_id.is_none() || title.tvdb_id == self.spec.tvdb_id;
        Ok(is_same && !work.is_used_by_others(title.id, user).await?)
    }

    /// Gives the title of an entry the number the row knows it by, if it had none, and the
    /// episodes only `TheTVDB` has. A title that others use too stays as it is, and so does one that
    /// has the number already, since a file speaks for its owner only: what they have moves to the
    /// title with the number, and the two are never joined. Gives the pictures that nothing shows
    /// after that.
    async fn number_title(
        &self,
        work: &mut Work,
        (user, title): (i32, i32),
    ) -> Result<Vec<i32>, Refusal> {
        let Some(title) = work.lock_title(title).await? else {
            return Ok(Vec::new());
        };
        let Some(number) = self.number_for(&title) else {
            self.store_series(work, &title).await?;
            return Ok(Vec::new());
        };
        let is_numbered = self.may_number(work, (user, &title)).await?
            && work.give_number(title.id, number, &self.fill()).await?;
        let (title, gone) = if is_numbered {
            (work.title(title.id).await?.unwrap_or(title), Vec::new())
        } else {
            // One number only: the other may be the shared title's own.
            let spec = TitleSpec {
                tvdb_id: self.spec.tvdb_id.filter(|_| self.spec.tmdb_id.is_none()),
                ..self.spec.clone()
            };
            work.move_own((user, &title), &spec).await?
        };
        self.store_series(work, &title).await?;
        Ok(gone)
    }

    /// Keeps the name and the episodes `TheTVDB` has for a series the film catalogue doesn't know.
    /// Not on the title of another series, which the name alone led to.
    async fn store_series(&self, work: &mut Work, title: &Title) -> Result<(), Refusal> {
        let is_it = has_no_number(title) && title.tvdb_id == self.spec.tvdb_id;
        let Some(episodes) = self.episodes.as_ref().filter(|_| is_it) else {
            return Ok(());
        };
        work.name_title(title.id, &self.spec.title).await?;
        if !episodes.is_empty() {
            work.store_episodes(title.id, episodes).await?;
        }
        Ok(())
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
        let is_changed = is_graded || kept != Kept::of(entry);
        self.date(work, (entry.id, is_changed)).await?;
        Ok(is_changed)
    }

    /// Gives a film that was watched its first watch, unless it has one. A planned film that was only
    /// graded has none: what holds its grade becomes the watch, with the export's date. That shows only as
    /// long as its status changes, so both are done in one transaction.
    async fn date(&self, work: &mut Work, (entry, is_changed): (i32, bool)) -> Result<(), Refusal> {
        let Some(moment) = &self.watched else {
            return Ok(());
        };
        if work.latest_event((entry, Scope::Whole)).await?.is_none() {
            work.add_first_watch(entry, moment).await?;
        } else if is_changed {
            work.watch_what_was_graded(entry, moment).await?;
        } else {
            return Ok(());
        }
        Ok(work.refresh_last_watched(entry).await?)
    }
}

/// What became of a row that had no entry.
enum Made {
    /// It has one now. With the pictures that nothing shows any more.
    New(i32, Vec<i32>),
    /// The account has one of that title already.
    Theirs(i32),
    /// The one it had went away meanwhile.
    Nothing,
}

impl Import<'_> {
    /// Finds or makes the entry of a row and puts into it what the row has. None when the entry
    /// went away meanwhile.
    pub async fn put(&self, row: &Row) -> Result<Option<Outcome>, Refusal> {
        let names = Names {
            kind: row.spec.kind,
            tmdb_id: row.spec.tmdb_id,
            tvdb_id: row.tvdb_id,
            key: &row.key,
            by_name: row.by_name,
        };
        if let Some(entry) = self.known.find(names) {
            return self.fill(row, entry).await;
        }
        self.make(row).await
    }

    async fn make(&self, row: &Row) -> Result<Option<Outcome>, Refusal> {
        match patiently(|| self.make_once(row)).await? {
            Made::New(entry, gone) => {
                self.app.drop_pictures(gone).await;
                Ok(Some(Outcome {
                    entry,
                    is_new: true,
                    is_changed: false,
                    is_twice: false,
                }))
            }
            Made::Theirs(entry) => {
                let filled = self.fill(row, entry).await?;
                Ok(filled.map(|outcome| Outcome {
                    is_twice: true,
                    ..outcome
                }))
            }
            Made::Nothing => Ok(None),
        }
    }

    /// One try, in a transaction that gives way: it may move what the account has to another title.
    async fn make_once(&self, row: &Row) -> Result<Made, Refusal> {
        let mut work = self.begin_giving_way().await?;
        // A new entry writes its account, which comes before its title.
        work.lock_account(self.user).await?;
        let whose = (self.user, Adopts::OwnOf(self.user));
        let (title, gone) = work.title_for(whose, &row.spec).await?;
        let new = row.new_entry(self.user, title.id);
        let restored = Restored {
            rating: row.rating,
            added_at: None,
        };
        let Some(entry) = work.restore_entry(&new, &restored).await? else {
            let theirs = work.entry_of(self.user, title.id).await?;
            return Ok(theirs.map_or(Made::Nothing, Made::Theirs));
        };
        work.date_latest_status(entry, None).await?;
        row.store_series(&mut work, &title).await?;
        row.date(&mut work, (entry, false)).await?;
        work.commit().await?;
        Ok(Made::New(entry, gone))
    }

    async fn fill(&self, row: &Row, entry: i32) -> Result<Option<Outcome>, Refusal> {
        let filled = patiently(|| self.fill_once(row, entry)).await?;
        let Some((outcome, gone)) = filled else {
            return Ok(None);
        };
        self.app.drop_pictures(gone).await;
        Ok(Some(outcome))
    }

    /// One try, as [`Import::make_once`]. Gives the pictures that nothing shows after it, too.
    async fn fill_once(
        &self,
        row: &Row,
        entry: i32,
    ) -> Result<Option<(Outcome, Vec<i32>)>, Refusal> {
        let mut work = self.begin_giving_way().await?;
        // The entry before its title, as everywhere.
        let Some(there) = work.lock_entry(entry).await? else {
            return Ok(None);
        };
        let gone = if has_no_number(&there.title) {
            row.number_title(&mut work, (self.user, there.title.id))
                .await?
        } else {
            Vec::new()
        };
        // Its owner may have an entry of the title with the number too: that one stays.
        let entry = match work.lock_entry(entry).await? {
            Some(entry) => Some(entry),
            None => row.surviving(&mut work, self.user).await?,
        };
        let Some(entry) = entry else {
            return Ok(None);
        };
        let is_changed = row.put_into(&mut work, &entry).await?;
        work.commit().await?;
        let outcome = Outcome {
            entry: entry.id,
            is_new: false,
            is_changed,
            is_twice: false,
        };
        Ok(Some((outcome, gone)))
    }
}

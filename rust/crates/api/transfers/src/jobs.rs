/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.877178
+ Revised: 	2026/12/25 19:45:12.106892
*/

//! The imports under way: who has one, how far it is, and what they share.

mod reporter;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::limits::{LOOKED_INTO_AT_ONCE, MOST_COMING_IN, MOST_KEPT};
use crate::room::Room;
pub use reporter::Reporter;

/// How long the outcome of an import is told from memory. After that the database has it.
const REMEMBERED: Duration = Duration::from_mins(10);
/// How many imports unpack their pictures at once: that takes the most room on the disk.
const PICTURES_AT_ONCE: usize = 2;

/// Where a file is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// An export of Renar's own.
    Renar,
    /// One of TV Time's.
    TvTime,
}

impl Source {
    /// Every one, in the order a file is held against them.
    pub const EVERY: [Self; 2] = [Self::Renar, Self::TvTime];

    /// What the app calls it.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Renar => "renar",
            Self::TvTime => "tvtime",
        }
    }

    /// What people call it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Renar => "Renar",
            Self::TvTime => "TV Time",
        }
    }

    /// How many imports of it run at once. One of TV Time's asks the catalogues about every title.
    const fn at_once(self) -> usize {
        match self {
            Self::Renar => 5,
            Self::TvTime => 3,
        }
    }
}

/// How far an import is.
#[derive(Debug, Clone)]
pub struct Progress {
    /// What it is doing.
    pub stage: &'static str,
    /// Whether it ended.
    pub finished: bool,
    /// Why it failed.
    pub error: Option<&'static str>,
    /// What it did, once it ended.
    pub summary: Option<Value>,
    /// How many rows of the stage are done.
    pub done: usize,
    /// Out of how many.
    pub total: usize,
    updated: Instant,
}

impl Progress {
    fn started() -> Self {
        Self {
            stage: "Starting",
            finished: false,
            error: None,
            summary: None,
            done: 0,
            total: 0,
            updated: Instant::now(),
        }
    }
}

#[derive(Debug, Default)]
struct State {
    /// Who has a file coming in.
    sending: HashSet<i32>,
    /// Who has an import, from before its file is looked into until everything it took is back.
    claimed: HashSet<i32>,
    progress: HashMap<(i32, Source), Progress>,
}

/// What the imports share.
pub struct Imports {
    state: Mutex<State>,
    /// Room for files that are coming in.
    pub coming_in: Arc<Room>,
    /// Room for the files of imports under way.
    pub kept: Arc<Room>,
    /// How many files are looked into at once.
    pub looks: Semaphore,
    /// Whoever reads an archive waits here for their turn.
    pub readers: Semaphore,
    /// Whoever unpacks pictures does here.
    pub pictures: Semaphore,
    renar: Arc<Semaphore>,
    tv_time: Arc<Semaphore>,
}

impl Default for Imports {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            coming_in: Room::of(MOST_COMING_IN),
            kept: Room::of(MOST_KEPT),
            looks: Semaphore::new(LOOKED_INTO_AT_ONCE),
            readers: Semaphore::new(1),
            pictures: Semaphore::new(PICTURES_AT_ONCE),
            renar: Arc::new(Semaphore::new(Source::Renar.at_once())),
            tv_time: Arc::new(Semaphore::new(Source::TvTime.at_once())),
        }
    }
}

/// What someone has only one of, let go when it is dropped.
pub struct Claim {
    imports: Arc<Imports>,
    user: i32,
    what: Claimed,
}

/// See [`Claim`].
#[derive(Debug, Clone, Copy)]
pub enum Claimed {
    /// A file coming in.
    Sending,
    /// An import.
    Import,
}

impl State {
    const fn of(&mut self, what: Claimed) -> &mut HashSet<i32> {
        match what {
            Claimed::Sending => &mut self.sending,
            Claimed::Import => &mut self.claimed,
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.imports.state().of(self.what).remove(&self.user);
    }
}

impl Imports {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Claims something for someone. None when they have one already.
    #[must_use]
    pub fn claim(self: &Arc<Self>, user: i32, what: Claimed) -> Option<Claim> {
        let is_free = self.state().of(what).insert(user);
        is_free.then(|| Claim {
            imports: Arc::clone(self),
            user,
            what,
        })
    }

    /// A place among the imports of this kind. None when all are taken.
    #[must_use]
    pub fn slot(&self, source: Source) -> Option<OwnedSemaphorePermit> {
        let slots = match source {
            Source::Renar => &self.renar,
            Source::TvTime => &self.tv_time,
        };
        Arc::clone(slots).try_acquire_owned().ok()
    }

    /// The import of someone's that memory knows of: the one that runs, or the last that ended.
    /// Until all it took is given back it isn't over, as another file would still be refused.
    #[must_use]
    pub fn progress(&self, user: i32) -> Option<(Source, Progress)> {
        let mut state = self.state();
        let is_claimed = state.of(Claimed::Import).contains(&user);
        let theirs = Source::EVERY
            .into_iter()
            .filter_map(|source| Some((source, state.progress.get(&(user, source))?)));
        let (source, found) = theirs.max_by_key(|(_, one)| (!one.finished, one.updated))?;
        let mut found = found.clone();
        found.finished = found.finished && !is_claimed;
        Some((source, found))
    }

    fn begin(&self, user: i32, source: Source) {
        let mut state = self.state();
        state.progress.retain(|(_, kind), one| {
            *kind != source || !one.finished || one.updated.elapsed() <= REMEMBERED
        });
        state.progress.insert((user, source), Progress::started());
    }

    fn change(&self, of: (i32, Source), change: impl FnOnce(&mut Progress)) {
        let mut state = self.state();
        let progress = state.progress.entry(of).or_insert_with(Progress::started);
        change(progress);
        progress.updated = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Claimed, Imports, Source};

    #[test]
    fn someone_has_one_import_at_a_time() {
        let imports = Arc::new(Imports::default());
        let first = imports.claim(1, Claimed::Import);
        assert!(first.is_some());
        assert!(imports.claim(1, Claimed::Import).is_none());
        assert!(imports.claim(2, Claimed::Import).is_some(), "others may");
        assert!(imports.claim(1, Claimed::Sending).is_some());
        drop(first);
        assert!(imports.claim(1, Claimed::Import).is_some());
    }

    #[test]
    fn each_source_has_places_of_its_own() {
        let imports = Imports::default();
        let taken: Vec<_> = (0..3).map(|_| imports.slot(Source::TvTime)).collect();
        assert!(taken.iter().all(Option::is_some));
        assert!(imports.slot(Source::TvTime).is_none());
        assert!(imports.slot(Source::Renar).is_some());
        drop(taken);
        assert!(imports.slot(Source::TvTime).is_some());
    }

    #[test]
    fn a_running_import_is_told_before_one_that_ended_and_is_over_once_it_is_let_go() {
        let imports = Arc::new(Imports::default());
        assert!(imports.progress(1).is_none());
        let claim = imports.claim(1, Claimed::Import);
        imports.begin(1, Source::Renar);
        imports.begin(1, Source::TvTime);
        imports.change((1, Source::TvTime), |one| one.finished = true);
        let told = imports.progress(1).map(|(source, _)| source);
        assert_eq!(told, Some(Source::Renar));
        imports.change((1, Source::Renar), |one| one.finished = true);
        let (_, held) = imports.progress(1).expect("known");
        assert!(!held.finished, "another file would be refused");
        drop(claim);
        let (source, over) = imports.progress(1).expect("known");
        assert!(over.finished && source == Source::Renar);
        assert!(imports.progress(2).is_none());
    }
}

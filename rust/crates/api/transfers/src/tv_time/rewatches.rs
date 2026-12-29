/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.928912
+ Revised: 	2026/12/29 19:45:26.509920
*/

//! How often episodes were watched again. An export has a number for each, so an entry gets as
//! many as it lacks up to that: the same file twice adds nothing.

use std::collections::{BTreeMap, HashMap, HashSet};

use renar_platform_database::library::Kept;
use renar_platform_database::transfers::RestoredWatch;

use super::export::Rewatched;
use super::{Import, watch};
use crate::limits::MOST_REWATCHES;
use crate::progress::{self, Found};
use crate::refusal::Refusal;

/// What the rows of one entry add to it.
#[derive(Default)]
struct Added {
    /// Episodes it didn't have as watched.
    episodes: Vec<RestoredWatch>,
    events: Vec<RestoredWatch>,
    /// How many were left out because the import has a limit.
    too_many: usize,
}

/// Works out what an entry lacks.
struct Counter {
    /// How often each episode was watched again so far.
    held: HashMap<(i32, i32), usize>,
    watched: HashSet<(i32, i32)>,
    /// How many more this import adds.
    left: usize,
    added: Added,
}

impl Counter {
    fn add(&mut self, row: &Rewatched) {
        let Some(episode) = row.episode else {
            return;
        };
        let watch = watch(episode, row.at);
        if self.watched.insert(episode) {
            self.added.episodes.push(watch.clone());
        }
        let held = self.held.entry(episode).or_default();
        let lacking = row.times.saturating_sub(*held);
        let missing = lacking.min(self.left);
        *held += missing;
        self.left -= missing;
        self.added.too_many += lacking - missing;
        self.added
            .events
            .extend(std::iter::repeat_n(watch, missing));
    }
}

impl Import<'_> {
    /// Adds what an entry lacks of these. None when the entry is gone.
    async fn top_up(
        &self,
        entry: i32,
        (rows, left): (&[&Rewatched], usize),
    ) -> Result<Option<Added>, Refusal> {
        let mut work = self.begin().await?;
        let Some(held) = work.lock_entry(entry).await? else {
            return Ok(None);
        };
        let mut counter = Counter {
            held: HashMap::new(),
            watched: work.watched_numbers(entry).await?.into_iter().collect(),
            left,
            added: Added::default(),
        };
        // The first time isn't one of those it was watched again.
        let events = work.event_keys(entry).await?.into_iter();
        for event in events.filter(|event| !event.is_first) {
            if let Some(episode) = event.season.zip(event.episode) {
                *counter.held.entry(episode).or_default() += 1;
            }
        }
        for row in rows {
            counter.add(row);
        }
        let added = counter.added;
        work.restore_episodes(entry, &added.episodes).await?;
        work.restore_events(entry, &added.events).await?;
        if !added.episodes.is_empty() {
            progress::settle(&mut work, &held, (Kept::of(&held), Found::There)).await?;
        } else if !added.events.is_empty() {
            work.restamp_entry(entry).await?;
        }
        work.commit().await?;
        Ok(Some(added))
    }
}

/// Imports the rewatches.
pub async fn import(import: &mut Import<'_>, rewatches: &[Rewatched]) -> Result<(), Refusal> {
    import
        .reporter
        .stage("Importing rewatches", rewatches.len());
    let mut by_entry: BTreeMap<i32, Vec<&Rewatched>> = BTreeMap::new();
    for row in rewatches {
        let entry = row.series.and_then(|series| import.series.get(&series));
        match entry.filter(|_| row.episode.is_some() && row.times > 0) {
            Some(entry) => by_entry.entry(*entry).or_default().push(row),
            None => import.summary.rewatches_skipped += 1,
        }
    }
    let (mut left, mut done, mut too_many) = (MOST_REWATCHES, 0, 0);
    for (entry, rows) in by_entry {
        done += rows.len();
        match import.top_up(entry, (&rows, left)).await? {
            Some(added) => {
                left -= added.events.len();
                too_many += added.too_many;
                import.summary.rewatches += added.events.len();
            }
            None => import.summary.rewatches_skipped += rows.len(),
        }
        import.reporter.done(done);
    }
    import.summary.rewatches_skipped += too_many;
    if too_many > 0 {
        let user = import.user;
        tracing::warn!("rewatches of user_id={user} left out: an import adds {MOST_REWATCHES}");
    }
    Ok(())
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.585634
+ Revised: 	2026/12/29 19:45:26.475665
*/

//! The episodes someone watched.

use std::collections::{BTreeMap, HashSet};

use renar_platform_database::library::Kept;

use super::entries::Outcome;
use super::export::Seen;
use super::{Import, watch};
use crate::progress::{self, Found};
use crate::refusal::Refusal;
use crate::tally::Tally;

/// The episodes of an export, by the entry they belong to.
type ByEntry<'a> = BTreeMap<i32, Vec<&'a Seen>>;

fn by_entry<'a>(import: &Import<'_>, episodes: &'a [Seen]) -> ByEntry<'a> {
    let mut dropped = Tally::default();
    let every = import.series.values().map(|entry| (*entry, Vec::new()));
    let mut by_entry: ByEntry<'a> = every.collect();
    for seen in episodes {
        let entry = seen.series.and_then(|series| import.series.get(&series));
        let Some(entry) = entry.filter(|_| seen.episode.is_some()) else {
            dropped.drop_one("episode watches of no known show or number");
            continue;
        };
        by_entry.entry(*entry).or_default().push(seen);
    }
    dropped.log(import.user, "watch history");
    by_entry
}

impl Import<'_> {
    /// Adds the episodes an entry lacks and brings it up to date. Gives how many those were.
    async fn add_episodes(
        &self,
        (entry, found): (i32, Found),
        episodes: &[&Seen],
    ) -> Result<usize, Refusal> {
        let mut work = self.begin().await?;
        let Some(held) = work.lock_entry(entry).await? else {
            return Ok(0);
        };
        let known = work.watched_numbers(entry).await?;
        let mut known: HashSet<(i32, i32)> = known.into_iter().collect();
        let lacking = episodes.iter().filter_map(|seen| {
            let episode = seen.episode.filter(|episode| known.insert(*episode))?;
            Some(watch(episode, seen.at))
        });
        let lacking: Vec<_> = lacking.collect();
        work.restore_episodes(entry, &lacking).await?;
        progress::settle(&mut work, &held, (Kept::of(&held), found)).await?;
        work.commit().await?;
        Ok(lacking.len())
    }

    /// Counts what became of a series. One that is in the export twice counts once.
    fn count(&mut self, outcome: Outcome, touched: &HashSet<i32>) {
        if outcome.is_new {
            self.summary.shows += 1;
        } else if outcome.is_twice {
            // Its first row was counted.
        } else if outcome.is_changed || touched.contains(&outcome.entry) {
            self.summary.updated += 1;
        } else {
            self.summary.skipped += 1;
        }
    }
}

/// Adds the episodes of every entry, and notes which got any.
async fn add_all(
    import: &mut Import<'_>,
    (episodes, outcomes): (&[Seen], &[Outcome]),
    touched: &mut HashSet<i32>,
) -> Result<(), Refusal> {
    let mut done = 0;
    let new = outcomes.iter().filter(|outcome| outcome.is_new);
    let new: HashSet<i32> = new.map(|outcome| outcome.entry).collect();
    for (entry, episodes) in by_entry(import, episodes) {
        let added = import
            .add_episodes((entry, Found::from(new.contains(&entry))), &episodes)
            .await?;
        import.summary.episodes += added;
        if added > 0 {
            touched.insert(entry);
        }
        done += episodes.len();
        import.reporter.done(done);
    }
    Ok(())
}

/// Imports the episodes, and counts what became of the series, also when it can't go on.
pub async fn import(
    import: &mut Import<'_>,
    (episodes, outcomes): (&[Seen], &[Outcome]),
) -> Result<(), Refusal> {
    let total = episodes.len();
    import.reporter.stage("Importing episode history", total);
    let mut touched = HashSet::new();
    let ended = add_all(import, (episodes, outcomes), &mut touched).await;
    for outcome in outcomes {
        import.count(*outcome, &touched);
    }
    ended
}

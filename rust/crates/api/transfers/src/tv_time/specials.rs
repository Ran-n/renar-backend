/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.999467
+ Revised: 	2026/12/29 19:45:26.543693
*/

//! Specials. TV Time has them as titles of their own, so no catalogue finds them by name; many
//! are an episode of a series. What was watched and is known nowhere is looked for among those.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::vec::IntoIter;

use renar_api_shared::aside;
use renar_model_library::Status;
use renar_model_titles::Kind;
use renar_platform_database::library::Kept;
use renar_platform_database::{NewEntry, TitleSpec, Work};

use super::answers::Match;
use super::catalogue::Special;
use super::export::Export;
use super::names::{episode_likeness, series_and_episode};
use super::{Import, watch};
use crate::progress::{self, Found};
use crate::refusal::{Refusal, raced};
use crate::values::title_cell;

/// How alike an episode's name must be. A wrong one only misfiles a single episode, of a series
/// that was found by its own name.
const ALIKE: f64 = 0.75;

/// The episodes of the series looked at so far.
type Seasons = HashMap<i32, Arc<Vec<Special>>>;

/// The episode a special turned out to be.
struct Placed {
    series: Match,
    episode: (i32, i32),
}

/// The episode most like a name, if it is like it.
fn nearest(name: &str, episodes: &[Special]) -> Option<(i32, i32)> {
    let mut best = (None, 0.0);
    for episode in episodes {
        let likeness = episode_likeness(name, &episode.name);
        if likeness > best.1 {
            best = (Some(episode), likeness);
        }
    }
    let episode = best.0.filter(|_| best.1 >= ALIKE)?;
    Some((episode.season, episode.number?))
}

impl Import<'_> {
    /// The episode a name stands for, by each way to read it.
    async fn place(&self, name: &str, seasons: &mut Seasons) -> Option<Placed> {
        let catalogue = self.catalogue();
        for (series, episode) in series_and_episode(name) {
            let Some(mut found) = catalogue.series_named(&series).await else {
                continue;
            };
            let episodes = match seasons.get(&found.tmdb_id) {
                Some(known) => Arc::clone(known),
                None => catalogue.episodes(found.tmdb_id).await,
            };
            seasons.insert(found.tmdb_id, Arc::clone(&episodes));
            let nearest = aside(move || nearest(&episode, &episodes)).await;
            let Some(episode) = nearest.ok().flatten() else {
                continue;
            };
            if found.name.is_empty() {
                found.name = title_cell(Some(&series));
            }
            return Some(Placed {
                series: found,
                episode,
            });
        }
        None
    }

    /// The entry of the series a special is of. One this account doesn't follow yet is added.
    async fn series_entry(&self, work: &mut Work, series: &Match) -> Result<i32, Refusal> {
        let spec = TitleSpec {
            kind: Kind::Series,
            tmdb_id: Some(series.tmdb_id),
            title: series.name.clone(),
            ..TitleSpec::default()
        };
        // Only read: an entry that is there is held before its title.
        if let Some(title) = work.find_title(spec.kind, spec.identity()).await?
            && let Some(entry) = work.entry_of(self.user, title.id).await?
        {
            return Ok(entry);
        }
        // A new one writes its account, which comes before its title.
        work.lock_account(self.user).await?;
        let title = work.find_or_create_title(&spec).await?;
        let new = NewEntry {
            user_id: self.user,
            title_id: title.id,
            status: Status::Watching,
            ..NewEntry::default()
        };
        let made = work.add_entry(&new).await?;
        let entry = made.ok_or_else(raced)?;
        work.date_latest_status(entry, None).await?;
        Ok(entry)
    }

    /// Marks a special as watched. False when it was already.
    async fn attach(
        &self,
        name: &str,
        (placed, export): (&Placed, &Export),
    ) -> Result<bool, Refusal> {
        let mut work = self.begin().await?;
        let entry = self.series_entry(&mut work, &placed.series).await?;
        let Some(held) = work.lock_entry(entry).await? else {
            return Err(raced());
        };
        if work.watched_numbers(entry).await?.contains(&placed.episode) {
            return Ok(false);
        }
        let at = export.films.named(name).and_then(|film| film.at);
        work.restore_episodes(entry, &[watch(placed.episode, at)])
            .await?;
        progress::settle(&mut work, &held, (Kept::of(&held), Found::There)).await?;
        work.commit().await?;
        Ok(true)
    }

    /// Whether what no catalogue knows may be a special: a film that was watched, or a series
    /// with episodes that were.
    fn may_be_special(&self, name: &str, (export, watched): (&Export, &HashSet<i32>)) -> bool {
        let is_seen_film = export.films.named(name).is_some_and(|film| film.is_watched);
        let series = self.unmatched.get(name);
        is_seen_film || series.is_some_and(|series| watched.contains(series))
    }
}

/// Attaches those of these names that are specials. The others are added to `unknown`, and those it
/// didn't get to stay.
async fn attach_all(
    import: &mut Import<'_>,
    export: &Export,
    (names, unknown): (&mut IntoIter<String>, &mut Vec<String>),
) -> Result<(), Refusal> {
    let numbered = export.episodes.iter().filter(|seen| seen.episode.is_some());
    let watched: HashSet<i32> = numbered.filter_map(|seen| seen.series).collect();
    let mut seasons = Seasons::new();
    for name in names {
        let placed = if import.may_be_special(&name, (export, &watched)) {
            import.place(&name, &mut seasons).await
        } else {
            None
        };
        let Some(placed) = placed else {
            unknown.push(name);
            continue;
        };
        match import.attach(&name, (&placed, export)).await {
            Ok(is_new) => import.summary.episodes += usize::from(is_new),
            Err(refusal) => import.fail("attaching a special", refusal)?,
        }
    }
    Ok(())
}

/// Finds the specials among what no catalogue knows. The rest stays told as unknown, also when it can't go
/// on.
pub async fn import(import: &mut Import<'_>, export: &Export) -> Result<(), Refusal> {
    let mut names = std::mem::take(&mut import.summary.unmatched).into_iter();
    let mut unknown = Vec::new();
    let ended = attach_all(import, export, (&mut names, &mut unknown)).await;
    unknown.extend(names);
    import.summary.unmatched = unknown;
    ended
}

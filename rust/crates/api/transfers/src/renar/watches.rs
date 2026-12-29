/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.203821
+ Revised: 	2026/12/29 15:33:55.448350
*/

//! The watches of an entry: its episodes, every time any of it was watched, and the grades of
//! its seasons.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use renar_api_titles::{Trouble, store_service};
use renar_platform_database::Work;
use renar_platform_database::library::Origin;
use renar_platform_database::transfers::RestoredWatch;
use serde_json::Value;

use super::Import;
use crate::refusal::Refusal;
use crate::tally::Tally;
use crate::values::{Row, episode, happened, is_given, rating, rows, season, utc_offset, whole};

const SCREENS: [&str; 5] = ["tv", "computer", "tablet", "phone", "cinema"];

/// What the film catalogue says of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    Stored,
    Unlisted,
    Unanswered,
}

/// The services the rows of an import name, each asked about once.
#[derive(Debug, Default)]
pub struct Services(HashMap<i32, Service>);

fn service_id(row: &Row) -> Option<i32> {
    whole(row.get("provider_id"), (1, i32::MAX))
}

impl Import<'_> {
    /// Makes sure the services that an entry was watched at are stored, under the catalogue's
    /// name and not the file's: everyone shares them. Done before the entry is held, as the
    /// catalogue may take its time.
    pub async fn know_services(&mut self, row: &Row) -> Result<(), Refusal> {
        let watches = ["episode_watches", "watch_events"].map(|name| rows(row.get(name)));
        let named: HashSet<i32> = watches.iter().flatten().filter_map(service_id).collect();
        for id in named {
            let known = self.services.0.get(&id);
            if known.is_some_and(|known| *known != Service::Unanswered) {
                continue;
            }
            if known.is_some() && self.films.is_lasting() {
                continue;
            }
            let told = match store_service(self.app, (id, "")).await {
                Ok(true) => Service::Stored,
                Ok(false) => Service::Unlisted,
                Err(Trouble::Films(_)) => Service::Unanswered,
                Err(trouble) => return Err(trouble.into()),
            };
            match told {
                Service::Stored => {}
                Service::Unlisted => self.films.answered(),
                Service::Unanswered => self.films.unanswered(),
            }
            self.services.0.insert(id, told);
        }
        Ok(())
    }
}

/// The grade in a row, counted as left out when it is none.
pub fn rating_of(row: &Row, dropped: &mut Tally) -> Option<i32> {
    let given = row.get("rating");
    let grade = rating(given);
    if grade.is_none() && is_given(given) {
        dropped.drop_one("ratings outside 1-100");
    }
    grade
}

/// Where a date comes from. One that says it was marked in the app comes in as imported: badges are
/// earned with what this server saw, and a file can be edited, so nothing from one of these earns any.
fn origin(row: &Row, dropped: &mut Tally) -> Option<Origin> {
    let given = row.get("date_origin").filter(|given| !given.is_null())?;
    match given.as_str().and_then(Origin::named) {
        Some(Origin::Marked) => Some(Origin::Imported),
        Some(origin) => Some(origin),
        None => {
            dropped.drop_one("watch events with an unknown date origin, kept without one");
            None
        }
    }
}

fn screen(row: &Row, dropped: &mut Tally) -> Option<String> {
    let given = row.get("screen").filter(|given| !given.is_null())?;
    let known = given.as_str().filter(|given| SCREENS.contains(given));
    if known.is_none() {
        dropped.drop_one("watch screens not understood");
    }
    known.map(str::to_owned)
}

/// Reads the watches of one entry.
struct Reader<'a> {
    services: &'a Services,
    dropped: &'a mut Tally,
}

impl Reader<'_> {
    fn service(&mut self, row: &Row) -> Option<i32> {
        if !is_given(row.get("provider_id")) {
            return None;
        }
        let Some(id) = service_id(row) else {
            self.dropped.drop_one("watches without a usable service");
            return None;
        };
        match self.services.0.get(&id) {
            Some(Service::Stored) => return Some(id),
            Some(Service::Unlisted) => {
                self.dropped
                    .drop_one("watches on a service TMDB does not list");
            }
            Some(Service::Unanswered) | None => self
                .dropped
                .drop_one("watches on a service TMDB could not be asked about"),
        }
        None
    }

    fn watch(
        &mut self,
        row: &Row,
        (episode, at): (Option<(i32, i32)>, DateTime<Utc>),
    ) -> RestoredWatch {
        RestoredWatch {
            episode,
            at,
            screen: screen(row, self.dropped),
            provider_id: self.service(row),
            rating: rating_of(row, self.dropped),
            is_first: row.get("is_first_watch") == Some(&Value::Bool(true)),
            utc_offset: utc_offset(row.get("utc_offset_minutes")),
            origin: origin(row, self.dropped),
            from_export: true,
        }
    }

    /// The episodes that aren't known yet. One without a date that can be read is kept as if
    /// watched now.
    fn episodes(&mut self, given: &[Row], known: Vec<(i32, i32)>) -> Vec<RestoredWatch> {
        let mut known: HashSet<(i32, i32)> = known.into_iter().collect();
        let mut read = Vec::new();
        for row in given {
            let numbers = season(row.get("season")).zip(episode(row.get("episode")));
            let Some(numbers) = numbers else {
                self.dropped
                    .drop_one("episode watches without a usable number");
                continue;
            };
            if !known.insert(numbers) {
                continue;
            }
            let at = happened(row.get("watched_at")).unwrap_or_else(|| {
                let reason =
                    "episode watches with an unreadable or future date, kept with the import time";
                self.dropped.drop_one(reason);
                Utc::now()
            });
            read.push(self.watch(row, (Some(numbers), at)));
        }
        read
    }

    /// What tells an event apart: its episode, none for a whole title, and its moment.
    fn event_key(&mut self, row: &Row) -> Option<EventAt> {
        let (season_given, episode_given) = (row.get("season"), row.get("episode"));
        let numbers = if is_given(season_given) || is_given(episode_given) {
            let numbers = season(season_given).zip(episode(episode_given));
            if numbers.is_none() {
                self.dropped
                    .drop_one("watch events without a usable number");
                return None;
            }
            numbers
        } else {
            None
        };
        let at = happened(row.get("watched_at"));
        if at.is_none() {
            self.dropped
                .drop_one("watch events without a date that can be");
        }
        Some((numbers, at?))
    }

    /// The events that aren't known yet. Two of one episode and moment are told apart by how
    /// many there are: the second in the file is only added when the entry has fewer than two. So
    /// the same file adds nothing again, and two rewatches of one date are both kept.
    fn events(
        &mut self,
        given: &[Row],
        (known, left): (&KnownEvents, &mut usize),
    ) -> Vec<RestoredWatch> {
        let mut in_file: HashMap<EventAt, usize> = HashMap::new();
        let mut begun = known.begun.clone();
        let mut read = Vec::new();
        for row in given {
            let Some(key) = self.event_key(row) else {
                continue;
            };
            let count = in_file.entry(key).or_default();
            *count += 1;
            if *count <= known.counts.get(&key).copied().unwrap_or_default() {
                continue;
            }
            if *left == 0 {
                self.dropped.drop_one("watch events over the import limit");
                continue;
            }
            *left -= 1;
            let mut watch = self.watch(row, key);
            // There is one first watch: the one that is there stays it.
            watch.is_first = watch.is_first && begun.insert(key.0);
            read.push(watch);
        }
        read
    }

    fn seasons(&mut self, given: &[Row], known: &[(i32, i32)]) -> Vec<(i32, i32)> {
        let mut known: HashSet<i32> = known.iter().map(|(season, _)| *season).collect();
        let mut read = Vec::new();
        for row in given {
            let graded = season(row.get("season")).zip(rating(row.get("rating")));
            let Some((season, rating)) = graded else {
                self.dropped
                    .drop_one("season ratings without a usable season or rating");
                continue;
            };
            if known.insert(season) {
                read.push((season, rating));
            }
        }
        read
    }
}

/// An episode, or none for the whole, and a moment.
type EventAt = (Option<(i32, i32)>, DateTime<Utc>);

/// The events an entry has.
#[derive(Default)]
struct KnownEvents {
    counts: HashMap<EventAt, usize>,
    /// What has a first watch.
    begun: HashSet<Option<(i32, i32)>>,
}

impl KnownEvents {
    async fn of(work: &mut Work, entry: i32) -> Result<Self, Refusal> {
        let mut known = Self::default();
        for event in work.event_keys(entry).await? {
            let numbers = event.season.zip(event.episode);
            *known.counts.entry((numbers, event.watched_at)).or_default() += 1;
            if event.is_first {
                known.begun.insert(numbers);
            }
        }
        Ok(known)
    }
}

/// How much was added to an entry.
#[derive(Debug, Clone, Copy, Default)]
pub struct Added {
    pub episodes: usize,
    /// How many episodes the entry has as watched now.
    pub marked: usize,
    events: usize,
    seasons: usize,
}

impl Added {
    pub const fn is_any(self) -> bool {
        self.episodes + self.events + self.seasons > 0
    }

    /// Whether it was watched at some time that wasn't known.
    pub const fn has_watches(self) -> bool {
        self.episodes + self.events > 0
    }
}

/// Adds the watches and grades of a row that its entry lacks. The caller holds the entry.
pub async fn restore(
    import: &mut Import<'_>,
    work: &mut Work,
    ((entry, row), dropped): ((i32, &Row), &mut Tally),
) -> Result<Added, Refusal> {
    let given = |name| rows(row.get(name));
    let mut reader = Reader {
        services: &import.services,
        dropped,
    };
    let known = work.watched_numbers(entry).await?;
    let marked = known.len();
    let episodes = reader.episodes(&given("episode_watches"), known);
    if episodes.iter().any(|watch| watch.rating.is_some()) {
        // A grade writes a total that many share, and the account comes before those.
        work.lock_account(import.user).await?;
    }
    work.restore_episodes(entry, &episodes).await?;
    let known = KnownEvents::of(work, entry).await?;
    let left = &mut import.rewatches_left;
    let events = reader.events(&given("watch_events"), (&known, left));
    work.restore_events(entry, &events).await?;
    let known = work.season_ratings(entry).await?;
    let seasons = reader.seasons(&given("season_ratings"), &known);
    work.restore_season_ratings(entry, &seasons).await?;
    Ok(Added {
        episodes: episodes.len(),
        marked: marked + episodes.len(),
        events: events.len(),
        seasons: seasons.len(),
    })
}

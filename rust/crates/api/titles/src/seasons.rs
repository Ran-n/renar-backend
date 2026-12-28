/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.959533
+ Revised: 	2026/12/28 04:21:22.014149
*/

//! Keeping the episodes of series up to date.
//!
//! A season whose last stored episode was shown, and of which the series' details speak of no
//! later one, is finished: nobody is asked about it. The day alone isn't enough, because the
//! catalogue often adds a season's episodes a few at a time. One with more episodes than the details
//! count is asked for again too: the catalogue took some back.
//!
//! An answer of today that can be read whole says what a season has, and what it doesn't list goes. An
//! old copy, given because the catalogue is silent, only adds.

use std::collections::BTreeMap;
use std::time::Instant;

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::{ApiError, App};
use renar_model_titles::fields::{count, day, items, minutes, object, objects, text_cut};
use renar_outside_tmdb::{Payload, TmdbError};
use renar_platform_database::{NewEpisode, SeasonState, Title};

use crate::Trouble;
use crate::stored::{Fetch, Wanted, told};
use crate::waiting::{in_time, patience_ends};

/// How long a season that was shown and has no runtimes waits before it is asked for again: the
/// catalogue may have none for it.
const RUNTIMES_AGAIN: TimeDelta = TimeDelta::days(30);
const LONGEST_NAME: usize = 300;

/// What a series' stored details say of its seasons, and since when.
struct Announced {
    /// The last episode they speak of, by season.
    last: BTreeMap<i32, i32>,
    /// How many episodes a season has.
    counts: BTreeMap<i32, i32>,
    since: Option<DateTime<Utc>>,
}

impl Announced {
    fn of(&self, season: i32) -> i32 {
        self.last.get(&season).copied().unwrap_or(0)
    }

    /// Whether what is stored of a season isn't all they speak of, or is more than they count.
    fn differs_from(&self, season: i32, state: &SeasonState) -> bool {
        let counted = self.counts.get(&season);
        state.last < self.of(season) || counted.is_some_and(|counted| state.count > *counted)
    }
}

async fn announced(app: &App, title: i32) -> Result<Announced, ApiError> {
    let slot = Fetch::english(Wanted::Details).slot();
    let mut work = app.database.begin().await?;
    let stored = work.stored_answer(title, slot).await?;
    let mut last = BTreeMap::new();
    let Some(details) = stored else {
        return Ok(Announced {
            last,
            counts: BTreeMap::new(),
            since: None,
        });
    };
    let counts = objects(details.payload.get("seasons")).filter_map(|season| {
        let episodes = count(season.get("episode_count")).filter(|episodes| *episodes > 0)?;
        Some((count(season.get("season_number"))?, episodes))
    });
    let counts = counts.collect();
    for name in ["last_episode_to_air", "next_episode_to_air"] {
        let episode = object(details.payload.get(name));
        let read = |field| count(episode.get(field)).filter(|number| *number > 0);
        if let (Some(season), Some(number)) = (read("season_number"), read("episode_number")) {
            let known = last.entry(season).or_insert(number);
            *known = number.max(*known);
        }
    }
    Ok(Announced {
        last,
        counts,
        since: Some(details.fetched_at),
    })
}

/// What an answer lists of a season, and whether all of it could be read.
fn episodes(season: i32, told: &Payload) -> (Vec<NewEpisode>, bool) {
    let read = |one: &serde_json::Map<_, _>| {
        Some(NewEpisode {
            season,
            number: count(one.get("episode_number"))?,
            name: text_cut(one.get("name"), LONGEST_NAME),
            air_date: day(one.get("air_date").filter(|day| !day.is_null())),
            runtime: minutes(one.get("runtime")),
        })
    };
    let read: Vec<NewEpisode> = objects(told.get("episodes")).filter_map(read).collect();
    let is_whole = read.len() == items(told.get("episodes")).len();
    (read, is_whole)
}

/// How much of what was wanted of a series is known now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synced {
    /// All that the catalogue has.
    Whole,
    /// Some seasons weren't asked for in time, or the catalogue gave no answer for them or an old one,
    /// or nobody knows how many there are.
    Partly,
}

/// What came of asking for a season.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Season {
    /// What is stored of it is what the catalogue lists.
    Listed,
    /// The catalogue has none, or lists nothing in it.
    Empty,
    /// It lists something that can't be read.
    Muddled,
    /// It gave no answer, or an old one.
    Unanswered,
}

/// Whether a question that failed was answered all the same: that the catalogue has nothing is as good
/// an answer as any. `what` names it for the log.
fn is_answered(trouble: Trouble, what: &str) -> Result<bool, ApiError> {
    let is_none = matches!(trouble, Trouble::Films(TmdbError::NotFound));
    trouble.pass_over(what)?;
    Ok(is_none)
}

/// A series and its number at the catalogue.
#[derive(Clone, Copy)]
struct Series<'a> {
    title: &'a Title,
    number: i32,
}

impl Series<'_> {
    /// Asks for a season and keeps its episodes. One that can't be had is left for another time, so
    /// it never stops the others.
    async fn fetch(self, app: &App, (season, newer_than): Wish) -> Result<Season, ApiError> {
        let fetch = Fetch {
            // Never through the memory of answers: the task that brings every series up to date
            // would fill it with seasons that are in the database already.
            newer_than: newer_than.or(Some(DateTime::UNIX_EPOCH)),
            ..Fetch::english(Wanted::Season(season))
        };
        let told = match told(app, (self.title.kind, self.number), &fetch).await {
            Ok(told) => told,
            Err(trouble) => {
                let what = format!("season {season} of title {}", self.title.id);
                let is_answered = is_answered(trouble, &what)?;
                return Ok(if is_answered {
                    Season::Empty
                } else {
                    Season::Unanswered
                });
            }
        };
        let (episodes, is_whole) = episodes(season, &told.payload);
        let mut work = app.database.begin().await?;
        // It may have been joined to another meanwhile.
        if work.lock_title(self.title.id).await?.is_none() {
            return Ok(Season::Unanswered);
        }
        if told.is_old || !is_whole {
            work.store_episodes(self.title.id, &episodes).await?;
        } else {
            work.replace_season((self.title.id, season), &episodes)
                .await?;
        }
        work.commit().await?;
        Ok(match (told.is_old, is_whole) {
            (true, _) => Season::Unanswered,
            (false, false) => Season::Muddled,
            (false, true) if episodes.is_empty() => Season::Empty,
            (false, true) => Season::Listed,
        })
    }

    /// Asks for every season of a series whose episodes are another catalogue's, and lets those go once
    /// all of its own are there.
    async fn fetch_own(
        self,
        app: &App,
        (seasons, until): (i32, Option<Instant>),
    ) -> Result<Synced, ApiError> {
        let (mut listed, mut is_clear, mut synced) = (Vec::new(), true, Synced::Whole);
        for season in 1..=seasons {
            if is_over(until) {
                return Ok(Synced::Partly);
            }
            match self.fetch(app, (season, None)).await? {
                Season::Listed => listed.push(season),
                Season::Empty => {}
                Season::Muddled => is_clear = false,
                Season::Unanswered => (is_clear, synced) = (false, Synced::Partly),
            }
        }
        if is_clear && !listed.is_empty() {
            let mut work = app.database.begin().await?;
            if work.lock_title(self.title.id).await?.is_some() {
                work.end_borrowing(self.title.id, &listed).await?;
                work.commit().await?;
            }
        }
        Ok(synced)
    }

    /// Whether a finished season should be asked for only because nobody knows how long its
    /// episodes run.
    async fn lacks_runtimes(self, app: &App, season: i32) -> Result<bool, ApiError> {
        let slot = Fetch::english(Wanted::Season(season)).slot();
        let mut work = app.database.begin().await?;
        let copy = work.stored_answer(self.title.id, slot).await?;
        Ok(copy.is_none_or(|copy| copy.fetched_at < Utc::now() - RUNTIMES_AGAIN))
    }

    /// What to ask about a season; none when it is known well enough.
    async fn wish(
        self,
        app: &App,
        (season, announced): (i32, &Announced),
    ) -> Result<Option<Wish>, ApiError> {
        let mut work = app.database.begin().await?;
        let state = work.season_state(self.title.id, season).await?;
        drop(work);
        let Some(state) = state else {
            return Ok(Some((season, None)));
        };
        if announced.differs_from(season, &state) {
            return Ok(Some((season, announced.since)));
        }
        if !was_shown(&state) {
            return Ok(Some((season, None)));
        }
        let is_wanted = !state.has_runtimes && self.lacks_runtimes(app, season).await?;
        Ok(is_wanted.then_some((season, None)))
    }
}

/// A season to ask for, and the moment before which a copy won't do.
type Wish = (i32, Option<DateTime<Utc>>);

fn is_over(until: Option<Instant>) -> bool {
    until.is_some_and(|until| Instant::now() > until)
}

fn was_shown(state: &SeasonState) -> bool {
    let today = Utc::now().date_naive();
    state.shown_on.is_some_and(|day| day < today)
}

/// Brings the episodes of a series up to date, season by season. `until` is when a caller who
/// makes someone wait has waited enough: the seasons left are for the next time. Whether any are.
///
/// # Errors
///
/// When the database fails; a catalogue that does is passed over.
pub async fn sync_seasons(
    app: &App,
    title: &Title,
    until: Option<Instant>,
) -> Result<Synced, ApiError> {
    let Some(number) = title.tmdb_id else {
        return Ok(Synced::Whole);
    };
    let Some(seasons) = title.total_seasons else {
        return Ok(Synced::Partly);
    };
    let series = Series { title, number };
    if app
        .database
        .begin()
        .await?
        .borrows_episodes(title.id)
        .await?
    {
        return series.fetch_own(app, (seasons, until)).await;
    }
    let announced = announced(app, title.id).await?;
    let mut synced = Synced::Whole;
    for season in 1..=seasons {
        if is_over(until) {
            return Ok(Synced::Partly);
        }
        if let Some(wish) = series.wish(app, (season, &announced)).await?
            && series.fetch(app, wish).await? == Season::Unanswered
        {
            synced = Synced::Partly;
        }
    }
    Ok(synced)
}

/// The same, with the details first of a series of which nobody knows how many seasons it has: it was
/// added while its catalogue was away.
///
/// # Errors
///
/// When the database fails; a catalogue that does is passed over.
pub async fn sync_series(
    app: &App,
    title: &Title,
    until: Option<Instant>,
) -> Result<Synced, ApiError> {
    let Some(number) = title.tmdb_id.filter(|_| title.total_seasons.is_none()) else {
        return sync_seasons(app, title, until).await;
    };
    let details = Fetch::english(Wanted::Details);
    let is_answered = match told(app, (title.kind, number), &details).await {
        Ok(told) => !told.is_old,
        Err(trouble) => is_answered(trouble, &format!("how many seasons title {} has", title.id))?,
    };
    let title = app.database.begin().await?.title(title.id).await?;
    match title.filter(|title| title.total_seasons.is_some()) {
        Some(title) => sync_seasons(app, &title, until).await,
        // The catalogue names none.
        None if is_answered => Ok(Synced::Whole),
        None => Ok(Synced::Partly),
    }
}

/// The same for a request, which waits until a moment at most ([`crate::patience_ends`]). The season
/// that is on its way then is stored all the same.
///
/// # Errors
///
/// When the database fails.
pub async fn sync_for_an_answer(
    app: &App,
    title: &Title,
    until: Instant,
) -> Result<Synced, ApiError> {
    let (asker, series) = (app.clone(), title.clone());
    let sync = async move { sync_series(&asker, &series, Some(until)).await };
    let synced = in_time(app, until, sync).await;
    synced.unwrap_or(Ok(Synced::Partly))
}

/// Asks only for the seasons whose stored details speak of an episode that isn't stored, or of which
/// more are stored than they count: for
/// whoever has just stored fresh details.
///
/// # Errors
///
/// When the database fails.
pub async fn sync_announced_seasons(app: &App, title: &Title) -> Result<(), ApiError> {
    let Some(number) = title.tmdb_id else {
        return Ok(());
    };
    let announced = announced(app, title.id).await?;
    for season in announced.last.keys() {
        let mut work = app.database.begin().await?;
        let state = work.season_state(title.id, *season).await?;
        drop(work);
        if state.is_none_or(|state| announced.differs_from(*season, &state)) {
            let series = Series { title, number };
            series.fetch(app, (*season, announced.since)).await?;
        }
    }
    Ok(())
}

/// Makes sure that the episodes of these seasons are stored, as far as the catalogue has them and
/// answers soon. A title added moments ago has none yet. Specials don't count: the catalogue isn't
/// asked for them here, so they would be missing for ever.
///
/// # Errors
///
/// When the database fails.
pub async fn ensure_seasons(app: &App, title: &Title, seasons: &[i32]) -> Result<(), ApiError> {
    let (Some(_), Some(total)) = (title.tmdb_id, title.total_seasons) else {
        return Ok(());
    };
    let mut wanted: Vec<i32> = seasons.to_vec();
    wanted.retain(|season| (1..=total).contains(season));
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() {
        return Ok(());
    }
    let mut work = app.database.begin().await?;
    let known = work.known_seasons(title.id, &wanted).await?;
    drop(work);
    if known.len() < wanted.len() {
        sync_for_an_answer(app, title, patience_ends()).await?;
    }
    Ok(())
}

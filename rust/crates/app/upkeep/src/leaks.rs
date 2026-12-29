/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:25:11.344942
+ Revised: 	2026/12/29 19:45:27.179056
*/

//! Looking for the episodes that got out before their air date, for the series of whoever wants to know.
//!
//! What was found is judged by [`judge`]. A name of a release or of a person never reaches this module,
//! so none can be logged or kept.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};
use renar_api_shared::{ApiError, App};
use renar_model_library::{FURTHEST_AHEAD, Sign, Verdict, is_due, judge};
use renar_outside_leaks::{Leaks, Wanted};
use renar_platform_database::leaks::{Awaited, Decider, EpisodeKey};

use crate::refresh::passed;
use crate::run::Done;

/// When each episode was last asked about, with everybody answering. A restart forgets it, which costs
/// one round.
#[derive(Default)]
struct Asked(Mutex<HashMap<EpisodeKey, DateTime<Utc>>>);

impl Asked {
    /// Those whose turn it is. The ones that nobody waits for any more are forgotten.
    fn due(&self, awaited: Vec<Awaited>, now: DateTime<Utc>) -> Vec<Awaited> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let last = std::mem::take(&mut *asked);
        let keys = awaited.iter().map(key);
        *asked = keys
            .filter_map(|key| Some((key, *last.get(&key)?)))
            .collect();
        let is_due = |one: &Awaited| is_due(one.air_date, asked.get(&key(one)).copied(), now);
        awaited.into_iter().filter(is_due).collect()
    }

    fn note(&self, episodes: &[Awaited], now: DateTime<Utc>) {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.extend(episodes.iter().map(|one| (key(one), now)));
    }
}

fn key(one: &Awaited) -> EpisodeKey {
    EpisodeKey {
        title_id: one.title_id,
        season: one.season,
        number: one.number,
    }
}

/// How many episodes a run opened, and how many it left for an admin.
#[derive(Debug, Clone, Copy, Default)]
struct Found {
    opened: usize,
    waiting: usize,
}

/// Writes down what the signs say of the episodes of a season.
async fn decide(
    app: &App,
    (season, signs): (&[Awaited], &[(i32, Sign)]),
) -> Result<Found, ApiError> {
    let mut found = Found::default();
    let mut work = app.database.begin().await?;
    for one in season {
        let of_it = signs.iter().filter(|(number, _)| *number == one.number);
        let of_it: Vec<Sign> = of_it.map(|(_, sign)| *sign).collect();
        let (is_new, what) = match judge(&of_it, one.air_date) {
            Verdict::Nothing => continue,
            Verdict::Suspected(first) => {
                let is_new = work.suspect_leak(key(one), first).await?;
                found.waiting += usize::from(is_new);
                (is_new, "waits for an admin")
            }
            Verdict::Leaked(first) => {
                let is_new = work
                    .open_leak(key(one), (Some(first), Decider::Server))
                    .await?;
                found.opened += usize::from(is_new);
                (is_new, "was opened")
            }
        };
        if is_new {
            let (title, season, number) = (one.title_id, one.season, one.number);
            tracing::info!("the leak of title {title} S{season:02}E{number:02} {what}");
        }
    }
    work.commit().await?;
    Ok(found)
}

/// Asks about the episodes of a season and writes down what comes of it.
async fn look(app: &App, leaks: &Leaks, season: &[Awaited]) -> Result<Found, ApiError> {
    let Some(first) = season.first() else {
        return Ok(Found::default());
    };
    let episodes: Vec<i32> = season.iter().map(|one| one.number).collect();
    let told = leaks
        .signs(Wanted {
            imdb_id: &first.imdb_id,
            title: &first.title,
            season: first.season,
            episodes: &episodes,
        })
        .await;
    let found = decide(app, (season, &told.signs)).await?;
    if told.is_whole {
        app.memory::<Asked>().note(season, Utc::now());
    }
    Ok(found)
}

/// Looks for the episodes that air from the day after tomorrow on: those of the next 14 days each hour,
/// and those up to 60 days ahead once a day. Without a proxy it asks nobody.
pub async fn check(app: App) -> Done {
    let leaks = match app.leaks.as_ref() {
        Ok(leaks) => leaks,
        Err(why) => return Ok(format!("nobody was asked: {why}")),
    };
    let now = Utc::now();
    let today = now.date_naive();
    let days = (today + TimeDelta::days(1), today + FURTHEST_AHEAD);
    let awaited = app.database.begin().await?.awaited_episodes(days).await?;
    let due = app.memory::<Asked>().due(awaited, now);
    let (mut opened, mut waiting) = (0, 0);
    let mut seasons = 0;
    for season in due.chunk_by(|a, b| (a.title_id, a.season) == (b.title_id, b.season)) {
        // The rest are still due the next time.
        if leaks.are_resting() {
            break;
        }
        let title = season.first().map_or(0, |one| one.title_id);
        let done = look(&app, leaks, season).await;
        let found = passed(&app, ("leak check", title), done).unwrap_or_default();
        opened += found.opened;
        waiting += found.waiting;
        seasons += 1;
    }
    Ok(format!(
        "{seasons} seasons asked about, {opened} leaks opened, {waiting} left for an admin"
    ))
}

#[cfg(test)]
mod tests {
    use chrono::Days;

    use super::*;

    fn awaited(number: i32, days: u64) -> Awaited {
        Awaited {
            title_id: 1,
            title: "Larkhollow".to_owned(),
            imdb_id: "tt0000001".to_owned(),
            season: 1,
            number,
            air_date: Utc::now().date_naive() + Days::new(days),
        }
    }

    #[test]
    fn an_episode_is_asked_about_again_when_it_is_its_turn() {
        let (asked, now) = (Asked::default(), Utc::now());
        let both = || vec![awaited(1, 3), awaited(2, 40)];
        let due = |at| asked.due(both(), at).iter().map(|one| one.number).collect();
        let first: Vec<i32> = due(now);
        assert_eq!(first, [1, 2]);
        asked.note(&both(), now);
        for (hours, expected) in [(0, vec![]), (1, vec![1]), (24, vec![1, 2])] {
            let numbers: Vec<i32> = due(now + TimeDelta::hours(hours));
            assert_eq!(numbers, expected, "{hours}");
        }
        // One that nobody waits for is forgotten.
        assert!(asked.due(Vec::new(), now).is_empty());
        let again: Vec<i32> = due(now);
        assert_eq!(again, [1, 2]);
    }
}

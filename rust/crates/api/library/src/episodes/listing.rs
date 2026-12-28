/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.357151
+ Revised: 	2026/12/28 08:29:08.968118
*/

//! What someone watched of one series.

use std::collections::{BTreeSet, HashMap};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, Call, Whole, json, some_moment};
use renar_api_titles::ensure_seasons;
use renar_model_titles::artwork_of_source;
use renar_platform_database::library::EpisodeWatch;
use renar_platform_database::{Account, Entry, Work};
use serde::Serialize;

use crate::owned::{NOT_FOUND, owned};
use crate::summary::Summary;

/// An episode that was watched.
#[derive(Serialize)]
struct Watched {
    season: i32,
    episode: i32,
    rating: Option<i32>,
    rewatch_count: i64,
    #[serde(rename = "watched_at", serialize_with = "some_moment")]
    at: Option<DateTime<Utc>>,
    utc_offset_minutes: Option<i32>,
    screen: Option<String>,
    provider_id: Option<i32>,
}

/// A picture someone put in place of an episode's.
#[derive(Serialize)]
struct Still {
    season: i32,
    episode: i32,
    #[serde(rename = "still_url")]
    url: String,
    #[serde(rename = "still_artwork_id")]
    artwork_id: Option<String>,
}

#[derive(Serialize)]
struct SeasonGrade {
    season: i32,
    rating: i32,
}

#[derive(Serialize)]
struct Episodes {
    #[serde(flatten)]
    summary: Summary,
    watched: Vec<Watched>,
    custom_stills: Vec<Still>,
    #[serde(rename = "season_ratings")]
    grades: Vec<SeasonGrade>,
    completed_seasons: Vec<i32>,
}

async fn watched(
    work: &mut Work,
    id: i32,
    marks: Vec<EpisodeWatch>,
) -> Result<Vec<Watched>, renar_api_shared::ApiError> {
    let rewatches: HashMap<(i32, i32), i64> = work
        .rewatch_counts(id)
        .await?
        .into_iter()
        .map(|(season, episode, count)| ((season, episode), count))
        .collect();
    let watched = marks.into_iter().map(|watch| {
        let count = rewatches.get(&(watch.season, watch.episode));
        Watched {
            season: watch.season,
            episode: watch.episode,
            rating: watch.rating,
            rewatch_count: count.copied().unwrap_or(0),
            at: watch.watched_at,
            utc_offset_minutes: watch.utc_offset_minutes,
            screen: watch.screen,
            provider_id: watch.provider_id,
        }
    });
    Ok(watched.collect())
}

/// Custom pictures are kept, but only shown while their owner is premium.
async fn stills(
    work: &mut Work,
    (account, entry): (&Account, &Entry),
) -> Result<Vec<Still>, renar_api_shared::ApiError> {
    if !account.is_premium(Utc::now()) {
        return Ok(Vec::new());
    }
    let stills = work.stills(entry.id).await?.into_iter().map(|still| Still {
        season: still.season,
        episode: still.episode,
        url: format!("/images/{}", still.hash),
        artwork_id: still.source.as_deref().and_then(artwork_of_source),
    });
    Ok(stills.collect())
}

/// `GET /media/{item_id}/episodes`
pub async fn list(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    path.finish()?;
    let entry = owned(&mut work, &account, id).await?;
    let watches = work.episode_watches(entry.id).await?;
    drop(work);
    let seasons: BTreeSet<i32> = watches.iter().map(|watch| watch.season).collect();
    let seasons: Vec<i32> = seasons.into_iter().collect();
    ensure_seasons(&call.app, &entry.title, &seasons).await?;
    let mut work = call.app.database.begin().await?;
    let entry = work.entry(id).await?.ok_or(NOT_FOUND)?;
    let season_ratings = work.season_ratings(entry.id).await?;
    let today = call.asked.latest_day(Utc::now());
    let out = Episodes {
        summary: Summary::of(&mut work, entry.id).await?,
        custom_stills: stills(&mut work, (&account, &entry)).await?,
        grades: season_ratings
            .into_iter()
            .map(|(season, rating)| SeasonGrade { season, rating })
            .collect(),
        completed_seasons: work.completed_seasons(&entry, (None, today)).await?,
        watched: watched(&mut work, entry.id, watches).await?,
    };
    json(StatusCode::OK, &out)
}

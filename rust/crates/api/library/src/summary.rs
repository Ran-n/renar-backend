/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.791819
+ Revised: 	2026/12/25 17:09:57.791819
*/

//! What every change of an entry's watches answers with: its grades and where it stands now.

use renar_api_shared::ApiError;
use renar_platform_database::{Entry, Work};
use serde::Serialize;

use crate::owned::NOT_FOUND;
use crate::ratings::mean;

/// See the module.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    overall_rating: Option<i32>,
    episode_avg: Option<i64>,
    combined_score: Option<i64>,
    rated_episodes: usize,
    rewatch_count: i64,
    item_status: &'static str,
    item_episodes_watched: i32,
    item_current_season: Option<i32>,
    item_current_episode: Option<i32>,
    /// Whether the change that was just made finished a season.
    pub season_completed: bool,
}

impl Summary {
    /// Of an entry as it is now.
    pub async fn of(work: &mut Work, id: i32) -> Result<Self, ApiError> {
        let entry: Entry = work.entry(id.into()).await?.ok_or(NOT_FOUND)?;
        let ratings: Vec<i32> = work
            .episode_watches(id)
            .await?
            .into_iter()
            .filter_map(|watch| watch.rating)
            .collect();
        let rated = ratings.len();
        let count = i64::try_from(rated).unwrap_or(i64::MAX);
        let sum = ratings.iter().copied().map(i64::from).sum();
        let average = (rated > 0).then(|| mean(sum, count));
        let total = entry.title.total_episodes.filter(|total| *total != 0);
        let is_all = total.is_some_and(|total| count >= total.into());
        let overall = entry.rating.filter(|rating| *rating != 0);
        let combined = overall
            .zip(average.filter(|average| *average != 0))
            .filter(|_| is_all)
            .map(|(overall, average)| mean(i64::from(overall) + average, 2));
        Ok(Self {
            overall_rating: entry.rating,
            episode_avg: average,
            combined_score: combined,
            rated_episodes: rated,
            rewatch_count: work.rewatch_count(id).await?,
            item_status: entry.status.name(),
            item_episodes_watched: entry.episodes_watched,
            item_current_season: entry.current_season,
            item_current_episode: entry.current_episode,
            season_completed: false,
        })
    }
}

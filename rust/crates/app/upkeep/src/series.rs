/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.985118
+ Revised: 	2026/12/28 00:57:32.181675
*/

//! New episodes of the series people follow, and the episodes of before.

use chrono::{TimeDelta, Utc};
use renar_api_shared::{ApiError, App, patiently};
use renar_api_titles::{sync_announced_seasons, sync_seasons};
use renar_model_titles::fields::{count, day, object, text};
use renar_outside_tmdb::Payload;
use renar_platform_database::upkeep::{Aired, Announced, Scan, Tracked};
use renar_platform_database::{Failure, Title};

use crate::refresh::{passed, refresh};
use crate::run::Done;

/// An episode older than this isn't news.
const RECENT: TimeDelta = TimeDelta::days(7);
/// How long it is remembered who was told of an episode: well past the last check that would tell.
const TOLD_KEPT: TimeDelta = TimeDelta::days(30);

/// The last episode of a series, if it was shown lately.
fn recent(title: &Title, told: &Payload) -> Option<Aired> {
    let last = object(told.get("last_episode_to_air"));
    let written = last
        .get("air_date")?
        .as_str()
        .filter(|day| !day.is_empty())?;
    let season = count(last.get("season_number"))?;
    let number = count(last.get("episode_number"))?;
    let Some(shown) = day(last.get("air_date")) else {
        tracing::warn!(
            "the last episode of title {} has no day that can be read",
            title.id
        );
        return None;
    };
    let today = Utc::now().date_naive();
    if shown > today || shown < today - RECENT {
        return None;
    }
    let name = text(last.get("name")).map_or_else(|| format!("Episode {number}"), str::to_owned);
    let series = text(told.get("name")).unwrap_or(&title.title);
    Some(Aired {
        season,
        number,
        title: format!("New episode: {series}"),
        body: format!("S{season:02}E{number:02} \u{b7} {name} \u{b7} aired {written}"),
    })
}

/// Brings one series up to date and tells whoever follows it of a new episode. How many it told.
async fn check(app: &App, series: Tracked) -> Result<usize, ApiError> {
    let Some((title, told)) = refresh(app, series).await? else {
        return Ok(0);
    };
    sync_announced_seasons(app, &title).await?;
    let Some(aired) = recent(&title, &told) else {
        return Ok(0);
    };
    Ok(announce(app, title.id, &aired).await?)
}

/// Tells whoever follows a series of an episode, a step at a time. How many it told.
async fn announce(app: &App, title: i32, aired: &Aired) -> Result<usize, Failure> {
    let (mut told, mut after) = (0, Some(0));
    while let Some(from) = after {
        let step = || async move {
            let mut work = app.database.begin_giving_way().await?;
            let told = work.announce((title, from), aired).await?;
            work.commit().await?;
            Ok::<_, Failure>(told)
        };
        let Announced { users, next } = patiently(step).await?;
        for user in &users {
            app.events.publish(*user, "notification_changed");
        }
        told += users.len();
        after = next;
    }
    Ok(told)
}

/// Looks for new episodes of every series that goes on.
pub async fn check_episodes(app: App) -> Done {
    let series = app.database.begin().await?.tracked(Scan::Airing).await?;
    let mut created = 0;
    for one in series {
        let done = check(&app, one).await;
        created += passed(&app, ("new-episode check", one.id), done).unwrap_or(0);
    }
    app.database.forget_told(Utc::now() - TOLD_KEPT).await?;
    Ok(format!("{created} new notifications"))
}

async fn sync(app: &App, series: Tracked) -> Result<(), ApiError> {
    let title = app.database.begin().await?.title(series.id).await?;
    match title {
        // What the catalogue doesn't tell now is for the next run.
        Some(title) => sync_seasons(app, &title, None).await.map(drop),
        None => Ok(()),
    }
}

/// Fills in the episodes of every series someone follows. One whose episodes are all known costs
/// a few reads.
pub async fn sync_history(app: App) -> Done {
    let series = app.database.begin().await?.tracked(Scan::Series).await?;
    for one in &series {
        let done = sync(&app, *one).await;
        passed(&app, ("episode history sync", one.id), done);
    }
    Ok(format!("{} shows checked", series.len()))
}

#[cfg(test)]
mod tests;

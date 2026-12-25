/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:03:02.096857
+ Revised: 	2026/12/25 17:24:59.452972
*/

//! `GET /stats` and `GET /stats/ranking`: what someone watched and read, and where that puts them.

mod activity;
mod ranking;
mod tally;

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, Call, Whole, json};
use renar_platform_database::Work;
use renar_platform_database::statistics::Counted;
use serde::Serialize;

pub use ranking::{ranking, ranking_metrics};

use activity::{Activity, Clock};
use tally::{Extras, LibraryTally, MostWatched, OwnPictures};

/// Fourteen hours either way, in minutes.
const FURTHEST_OFFSET: i64 = 840;

/// Everything the page shows.
#[derive(Serialize)]
struct Stats {
    #[serde(flatten)]
    library: LibraryTally,
    #[serde(flatten)]
    activity: Activity,
    total_items: usize,
    most_watched_shows: Vec<MostWatched>,
}

/// What the page is made from.
struct Read {
    entries: Vec<Counted>,
    extras: Extras,
    activity: Activity,
}

async fn read(
    work: &mut Work,
    (user, clock): (i32, Clock),
) -> renar_platform_database::Result<Read> {
    let entries = work.counted_entries(user).await?;
    let episodes = work.episodes_seen(user).await?;
    let finishes = work.finishes(user).await?;
    let usual = tally::DEFAULT_EPISODE_RUNTIME;
    let extras = Extras {
        corrections: work.runtime_corrections(user, usual).await?,
        rereads: work.rereads(user).await?,
    };
    let activity = Activity::of((&episodes, &finishes), clock);
    Ok(Read {
        entries,
        extras,
        activity,
    })
}

/// `utc_offset` (minutes east of UTC) is the caller's clock for watches that carry none.
pub async fn stats(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut query = call.query();
    let bounds = Whole::between(-FURTHEST_OFFSET, FURTHEST_OFFSET);
    let offset = query.or("utc_offset", &bounds, 0);
    query.finish()?;
    let now = Utc::now();
    let clock = Clock {
        now,
        utc_offset: i16::try_from(offset).unwrap_or_default(),
    };
    let read = read(&mut work, (account.id, clock)).await?;
    let library = LibraryTally::of(&read.entries, &read.extras);
    let own = if account.is_premium(now) {
        OwnPictures::Shown
    } else {
        OwnPictures::Hidden
    };
    let most_watched_shows = library.most_watched((&read.entries, &read.extras), own);
    json(
        StatusCode::OK,
        &Stats {
            library,
            activity: read.activity,
            total_items: read.entries.len(),
            most_watched_shows,
        },
    )
}

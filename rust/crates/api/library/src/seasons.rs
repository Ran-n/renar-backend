/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.734591
+ Revised: 	2026/12/28 08:29:09.236025
*/

//! Grading a whole season. It can be graded once every episode of it that aired is watched; the
//! grade is its own, worked out from no other.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, Call, Fields, Whole, empty, json};
use renar_api_titles::ensure_seasons;
use renar_model_titles::Kind;
use serde::Serialize;

use crate::owned::{held, number, owned};
use crate::requests::LARGEST;

const ONLY_SERIES: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Only a TV show has seasons",
);
const NOT_SEEN: ApiError = ApiError::Refused(
    StatusCode::CONFLICT,
    "Watch every aired episode of this season before rating it",
);

#[derive(Serialize)]
struct Grade {
    season: i32,
    rating: i32,
}

fn path_of(call: &Call) -> (Fields, i64, i32) {
    let mut path = call.path();
    let id = path.required("item_id", &Whole::any());
    let season = number(path.required("season", &Whole::between(0, LARGEST)));
    (path, id, season)
}

/// `PUT /media/{item_id}/seasons/{season}/rating`
pub async fn set_rating(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id, season) = path_of(&call);
    let mut fields = sent.fields();
    let rating = number(fields.required("rating", &Whole::between(1, 100)));
    Fields::finish_all([path, fields])?;
    let entry = owned(&mut work, &account, id).await?;
    if entry.title.kind != Kind::Series {
        return Err(ONLY_SERIES);
    }
    drop(work);
    ensure_seasons(&call.app, &entry.title, &[season]).await?;
    let mut work = call.app.database.begin().await?;
    let entry = held(&mut work, &account, entry.id).await?;
    let today = call.asked.latest_day(Utc::now());
    if work
        .completed_seasons(&entry, (Some(season), today))
        .await?
        .is_empty()
    {
        return Err(NOT_SEEN);
    }
    work.set_season_rating(entry.id, (season, rating)).await?;
    work.commit().await?;
    call.app.events.publish(account.id, "library_changed");
    json(StatusCode::OK, &Grade { season, rating })
}

/// `DELETE /media/{item_id}/seasons/{season}/rating`
pub async fn clear_rating(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let (path, id, season) = path_of(&call);
    path.finish()?;
    let entry = owned(&mut work, &account, id).await?;
    if work.clear_season_rating(entry.id, season).await? {
        work.commit().await?;
        call.app.events.publish(account.id, "library_changed");
    }
    Ok(empty())
}

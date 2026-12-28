/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.933365
+ Revised: 	2026/12/28 04:21:21.602111
*/

//! What came out already: the episodes that aired and the films released, the latest first.

mod left;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Instant;

use axum::http::StatusCode;
use chrono::{NaiveDate, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Text, Whole, json};
use renar_api_titles::{Synced, language, patience_ends, sync_for_an_answer};
use renar_model_library::{iso_date, quoted};
use renar_model_titles::Kind;
use renar_platform_database::library::Followed;
use renar_platform_database::{Account, Entry, Work};

use super::{Release, followed, name_in, release};
use left::fetch_later;

/// What one page keeps.
struct Cut {
    followed: Followed,
    /// The day the history stops before.
    before: NaiveDate,
    today: NaiveDate,
    limit: i64,
}

/// The day the history stops before: the one given, but never after today. Today's releases are
/// upcoming, not history.
fn before_of(given: Option<&str>, today: NaiveDate) -> Result<NaiveDate, ApiError> {
    let Some(given) = given else {
        return Ok(today);
    };
    let day = iso_date(given).ok_or_else(|| {
        let reason = format!("Invalid date: {}", quoted(given));
        ApiError::Explained(StatusCode::UNPROCESSABLE_ENTITY, reason)
    })?;
    Ok(day.min(today))
}

/// Brings the episodes of the series up to date, for as long as an answer may wait. The rest is
/// fetched after it.
async fn backfill(app: &App, series: &[Entry]) -> Result<(), ApiError> {
    let until = patience_ends();
    let mut left = Vec::new();
    for entry in series {
        if Instant::now() >= until
            || sync_for_an_answer(app, &entry.title, until).await? == Synced::Partly
        {
            left.push(entry.title.clone());
        }
    }
    fetch_later(app, left);
    Ok(())
}

async fn episodes(app: &App, account: &Account, cut: &Cut) -> Result<Vec<Release>, ApiError> {
    let series = app
        .database
        .begin()
        .await?
        .followed_series(cut.followed)
        .await?;
    backfill(app, &series).await?;
    let titles: Vec<i32> = series.iter().map(|entry| entry.title.id).collect();
    let by_title: HashMap<i32, &Entry> = series.iter().map(|one| (one.title.id, one)).collect();
    let mut work = app.database.begin().await?;
    let aired = work.aired_before(&titles, (cut.before, cut.limit)).await?;
    let releases = aired.into_iter().filter_map(|one| {
        let entry = by_title.get(&one.title_id)?;
        let part = (Some(one.season), Some(one.episode_number), one.name);
        Some(release((entry, account), (one.air_date, cut.today), part))
    });
    Ok(releases.collect())
}

async fn films(work: &mut Work, account: &Account, cut: &Cut) -> Result<Vec<Release>, ApiError> {
    let films = work
        .released_films(cut.followed, (cut.before, cut.limit))
        .await?;
    let releases = films.into_iter().filter_map(|entry| {
        let day = entry.title.release_date?;
        Some(release(
            (&entry, account),
            (day, cut.today),
            (None, None, None),
        ))
    });
    Ok(releases.collect())
}

/// The first `limit`, and the rest of the last one's day: the next page starts before that day,
/// so what was cut from it would never be shown.
fn whole_days(mut releases: Vec<Release>, limit: usize) -> Vec<Release> {
    if let Some(last) = releases.get(limit.saturating_sub(1)).map(|one| one.date) {
        let kept = releases
            .iter()
            .enumerate()
            .take_while(|(place, one)| *place < limit || one.date == last)
            .count();
        releases.truncate(kept);
    }
    releases
}

/// `GET /upcoming/history`
pub async fn history(call: Call) -> Answer {
    let (work, account) = call.app.signed_in(&call.asked).await?;
    drop(work);
    let mut query = call.query();
    let followed = followed(&mut query, &account);
    let before = query.optional("before", &Text::any());
    let limit = query.or("limit", &Whole::between(1, 100), 20);
    let language = language(&mut query);
    query.finish()?;
    let today = Utc::now().date_naive();
    let cut = Cut {
        followed,
        before: before_of(before.as_deref(), today)?,
        today,
        limit,
    };
    let is_wanted = |kind| followed.kind.is_none_or(|wanted| wanted == kind);
    let mut releases = Vec::new();
    if is_wanted(Kind::Series) {
        releases = episodes(&call.app, &account, &cut).await?;
    }
    if is_wanted(Kind::Film) {
        let mut work = call.app.database.begin().await?;
        releases.extend(films(&mut work, &account, &cut).await?);
    }
    // A stable sort: of one day, the episodes stay before the films.
    releases.sort_by_key(|one| Reverse(one.date));
    let limit = usize::try_from(cut.limit).unwrap_or(usize::MAX);
    let mut out = whole_days(releases, limit);
    let mut work = call.app.database.begin().await?;
    name_in((&call.app, &mut work), &mut out, language.as_deref()).await?;
    json(StatusCode::OK, &out)
}

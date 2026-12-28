/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.827177
+ Revised: 	2026/12/28 00:57:28.929024
*/

//! Bringing one title up to date with the film catalogue.

use std::time::Duration;

use renar_api_shared::{ApiError, App, patiently};
use renar_api_titles::store_details;
use renar_outside_tmdb::{DETAILS_EXTRAS, Payload, TmdbError};
use renar_platform_database::Title;
use renar_platform_database::upkeep::Tracked;

/// Between two titles, so a scan of thousands doesn't hurry the catalogue.
pub const PACE: Duration = Duration::from_millis(50);

/// The details of a film or series as they are now. They aren't kept in memory: a scan asks about
/// every title there is, and the database has them right after.
pub async fn details(app: &App, tracked: Tracked) -> Result<Payload, TmdbError> {
    let kind = tracked.kind.at_tmdb().ok_or(TmdbError::NotFound)?;
    let path = format!("/{kind}/{}", tracked.number);
    let query = [("append_to_response", DETAILS_EXTRAS)];
    app.catalogues.tmdb.get_anew(&path, &query).await
}

/// The catalogue deleted a number, or joined it to another. Without it the title is looked for
/// again by its name, instead of asking for the same number for ever.
async fn forget_number(app: &App, tracked: Tracked) -> Result<(), ApiError> {
    let Tracked { id, number, .. } = tracked;
    let mut work = app.database.begin().await?;
    let Some(title) = work.lock_title(id).await? else {
        return Ok(());
    };
    if title.tmdb_id != Some(number) {
        tracing::info!("title {id} got another number during the scan; {number} is gone, kept");
        return Ok(());
    }
    work.forget_number(id).await?;
    work.commit().await?;
    tracing::warn!("the film catalogue has no {number} any more: title {id} is matched again");
    Ok(())
}

/// Asks for a title's details and keeps them. None when the catalogue gives none, or the title
/// was deleted or got another number meanwhile. Each title is a transaction of its own, so no
/// scan holds up another or a request.
pub async fn refresh(app: &App, tracked: Tracked) -> Result<Option<(Title, Payload)>, ApiError> {
    let id = tracked.id;
    let told = match details(app, tracked).await {
        Ok(told) => told,
        Err(TmdbError::NotFound) => {
            forget_number(app, tracked).await?;
            return Ok(None);
        }
        Err(error) => {
            tracing::warn!("title {id} waits for the next scan: {error}");
            return Ok(None);
        }
    };
    let kept = patiently(|| keep(app, tracked, &told)).await?;
    Ok(kept.map(|title| (title, told)))
}

/// The transaction of it. The title as it was before.
async fn keep(app: &App, tracked: Tracked, told: &Payload) -> Result<Option<Title>, ApiError> {
    let id = tracked.id;
    let mut work = app.database.begin().await?;
    let title = work.lock_title(id).await?;
    let Some(title) = title.filter(|title| title.tmdb_id == Some(tracked.number)) else {
        tracing::info!("title {id} was joined to another or matched anew during the scan: skipped");
        return Ok(None);
    };
    store_details(&mut work, &title, told).await?;
    work.commit().await?;
    Ok(Some(title))
}

/// What was done with one title of a scan. A failure is only logged: people add and delete things
/// while it goes on, and the next titles still get their turn.
pub fn passed<T>(app: &App, (scan, id): (&str, i32), done: Result<T, ApiError>) -> Option<T> {
    let error = match done {
        Ok(done) => return Some(done),
        Err(error) => error,
    };
    if let ApiError::Database(failure) = &error {
        app.database.heal(failure);
    }
    tracing::error!("{scan} failed for title {id}: {error:?}");
    None
}

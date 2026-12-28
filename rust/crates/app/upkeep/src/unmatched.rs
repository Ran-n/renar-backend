/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:28.147368
+ Revised: 	2026/12/28 04:21:24.239191
*/

//! Trying again to find the films and series that nobody could match with the film catalogue. A
//! title is everyone's, so one that is found mends the entries of all who have it.

use renar_api_shared::{ApiError, App, join_ahead, patiently};
use renar_api_titles::{
    Match, film_named, series_named, series_of_tvdb, store_details, sync_series,
};
use renar_model_titles::Kind;
use renar_model_titles::fields::{count, text};
use renar_platform_database::upkeep::Tracked;
use renar_platform_database::{Fill, Identity, Title};

use crate::refresh::{PACE, details, passed};
use crate::run::Done;

/// The series with a number at `TheTVDB`: by that, or by the names it has there. The name of the
/// title isn't searched for, because it may be what somebody's file says. The match is everybody's,
/// so a file could join any series to a famous one.
async fn numbered(app: &App, number: i32) -> Option<Match> {
    let found = series_of_tvdb(app, &number.to_string()).await;
    if found.is_some() {
        return found;
    }
    for name in app.catalogues.tvdb.series(number).await?.names {
        let found = series_named(app, &name).await;
        if found.is_some() {
            return found;
        }
    }
    None
}

/// What the catalogue has for a title. A film that turns out to be a series is left for its
/// owner to relink: what someone wrote down about it can't be made to fit alone.
async fn found(app: &App, title: &Title) -> Option<Match> {
    if title.kind == Kind::Series {
        return match title.tvdb_id.filter(|number| *number != 0) {
            Some(number) => numbered(app, number).await,
            None => series_named(app, &title.title).await,
        };
    }
    let year = title.year.filter(|year| *year != 0);
    let year = year.map(|year| year.to_string());
    let (kind, found) = film_named(app, &title.title, year.as_deref()).await?;
    (kind == Kind::Film).then_some(found)
}

/// Gives a title its number and name. Another title may have the number already: then the two are
/// one. Gives the title that has it afterwards; none when somebody else was faster.
async fn link(app: &App, title: &Title, found: &Match) -> Result<Option<Tracked>, ApiError> {
    let Some(number) = count(found.get("id")) else {
        return Ok(None);
    };
    let mut work = app.database.begin().await?;
    let holder = work.holder_beside(title, Identity::Tmdb(number)).await?;
    drop(work);
    if let Some(holder) = holder {
        join_ahead(app, (title.id, holder)).await?;
    }
    let linked = patiently(|| give_number(app, (title.id, number), found)).await?;
    let Some((tracked, pictures)) = linked else {
        return Ok(None);
    };
    app.drop_pictures(pictures).await;
    Ok(Some(tracked))
}

/// The transaction of it. Gives the pictures too that nothing shows any more.
async fn give_number(
    app: &App,
    (id, number): (i32, i32),
    found: &Match,
) -> Result<Option<(Tracked, Vec<i32>)>, ApiError> {
    let mut work = app.database.begin_giving_way().await?;
    let title = work.lock_title(id).await?;
    let Some(title) = title.filter(|title| title.tmdb_id.is_none()) else {
        return Ok(None);
    };
    let field = if title.kind == Kind::Series {
        "name"
    } else {
        "title"
    };
    let fill = Fill {
        title: Some(text(found.get(field)).unwrap_or(&title.title).to_owned()),
        ..Fill::default()
    };
    let identity = Identity::Tmdb(number);
    let pictures = work.claim_number(&title, identity, &fill).await?;
    let Some(holder) = work.find_title(title.kind, identity).await? else {
        return Ok(None);
    };
    work.commit().await?;
    let tracked = Tracked {
        id: holder.id,
        kind: holder.kind,
        number,
    };
    Ok(Some((tracked, pictures)))
}

/// The rest of what the catalogue knows. The match is worth keeping without it.
async fn add_details(app: &App, matched: Tracked) -> Result<(), ApiError> {
    let told = match details(app, matched).await {
        Ok(told) => told,
        Err(error) => {
            tracing::warn!(
                "title {} was matched, its details wait: {error}",
                matched.id
            );
            return Ok(());
        }
    };
    let mut work = app.database.begin().await?;
    if let Some(title) = work.lock_title(matched.id).await? {
        store_details(&mut work, &title, &told).await?;
        work.commit().await?;
    }
    Ok(())
}

/// The episodes of `TheTVDB` that a series had until now give way to the film catalogue's. What that one
/// doesn't tell now is for the daily look at every series.
async fn change_episodes(app: &App, id: i32) -> Result<(), ApiError> {
    let mut work = app.database.begin().await?;
    if !work.borrows_episodes(id).await? {
        return Ok(());
    }
    let title = work.title(id).await?;
    drop(work);
    match title {
        Some(title) => sync_series(app, &title, None).await.map(drop),
        None => Ok(()),
    }
}

async fn try_again(app: &App, id: i32) -> Result<bool, ApiError> {
    let title = app.database.begin().await?.title(id).await?;
    let Some(title) = title.filter(|title| title.tmdb_id.is_none()) else {
        return Ok(false);
    };
    let Some(found) = found(app, &title).await else {
        return Ok(false);
    };
    let Some(matched) = link(app, &title, &found).await? else {
        return Ok(false);
    };
    let added = add_details(app, matched).await;
    passed(app, ("the details after a match", matched.id), added);
    let changed = change_episodes(app, matched.id).await;
    passed(app, ("the episodes after a match", matched.id), changed);
    Ok(true)
}

/// Looks for every title without a number at the film catalogue.
pub async fn retry(app: App) -> Done {
    let unmatched = app.database.begin().await?.unmatched().await?;
    let mut fixed = 0;
    for id in unmatched {
        let done = try_again(&app, id).await;
        if passed(&app, ("unmatched title retry", id), done) == Some(true) {
            fixed += 1;
            tokio::time::sleep(PACE).await;
        }
    }
    Ok(format!("{fixed} titles fixed"))
}

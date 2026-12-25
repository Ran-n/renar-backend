/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.563740
+ Revised: 	2026/12/25 18:37:27.563740
*/

//! Keeping what is known of films, and of everything someone has, up to date.

use renar_api_shared::App;
use renar_platform_database::upkeep::Scan;

use crate::refresh::{PACE, passed, refresh};
use crate::run::Done;

/// Asks again about the films that people wait for, so `/upcoming` knows their day.
pub async fn check_upcoming(app: App) -> Done {
    let films = app.database.begin().await?.tracked(Scan::Upcoming).await?;
    let mut refreshed = 0;
    for film in films {
        let done = refresh(&app, film).await;
        let done = passed(&app, ("film release check", film.id), done);
        refreshed += usize::from(done.flatten().is_some());
    }
    Ok(format!("{refreshed} titles refreshed"))
}

/// Asks again about every title someone has. The other scans leave out what is over, so only this
/// one ever sees a new poster of it.
pub async fn resync(app: App) -> Done {
    let titles = app
        .database
        .begin()
        .await?
        .tracked(Scan::Everything)
        .await?;
    let mut refreshed = 0;
    for title in titles {
        let done = refresh(&app, title).await;
        if passed(&app, ("TMDB resync", title.id), done)
            .flatten()
            .is_some()
        {
            refreshed += 1;
            tokio::time::sleep(PACE).await;
        }
    }
    Ok(format!("{refreshed} titles refreshed"))
}

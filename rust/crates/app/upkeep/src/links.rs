/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.734805
+ Revised: 	2026/12/28 15:01:07.716011
*/

//! Asking Wikidata again which films and series are based on which books.

use chrono::{TimeDelta, Utc};
use renar_api_shared::App;
use renar_api_titles::{Trouble, refresh_links};
use renar_outside_tmdb::TmdbError;
use renar_platform_database::Failure;

use crate::books::MOST_IN_A_ROW;
use crate::refresh::passed;
use crate::run::{Done, Failed};

/// How old the links of a title get.
const AGAIN_AFTER: TimeDelta = TimeDelta::days(30);
/// How long one that failed waits. It would be the first of every run otherwise.
const RETRY_AFTER: TimeDelta = TimeDelta::days(1);
const MOST_TITLES: i64 = 200;

/// Has a title that failed asked about again tomorrow.
async fn put_off(app: &App, title: i32) -> Result<(), Failure> {
    let mut work = app.database.begin().await?;
    let at = Utc::now() - AGAIN_AFTER + RETRY_AFTER;
    work.mark_checked(title, at).await?;
    work.commit().await
}

/// How many titles were asked about and how many failed.
#[derive(Default)]
struct Count {
    done: usize,
    failed: usize,
    /// How many a service gave no answer for, one after the other.
    in_a_row: usize,
}

impl Count {
    /// What became of one title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    async fn note(
        &mut self,
        (app, title): (&App, i32),
        done: Result<bool, Trouble>,
    ) -> Result<(), Failed> {
        let Err(trouble) = done else {
            self.done += 1;
            self.in_a_row = 0;
            return Ok(());
        };
        put_off(app, title).await?;
        match trouble {
            Trouble::Own(error) => {
                passed::<()>(app, ("adaptations refresh", title), Err(error));
                self.failed += 1;
            }
            Trouble::Links(_) | Trouble::Books(_) | Trouble::Films(TmdbError::Unavailable) => {
                tracing::warn!("the links of title {title} wait a day: {trouble:?}");
                self.failed += 1;
                self.in_a_row += 1;
            }
            Trouble::Films(_) | Trouble::Gone => {
                tracing::warn!("the links of title {title} wait a day: {trouble:?}");
            }
        }
        Ok(())
    }
}

/// Asks about the titles whose links are a month old, the oldest first. A title nobody opened yet
/// is asked about when somebody does. One that fails waits a day and keeps no other; after a few in a row
/// the service is away, and the rest wait for the next run.
pub async fn refresh_oldest(app: App) -> Done {
    let before = Utc::now() - AGAIN_AFTER;
    let due = app
        .database
        .begin()
        .await?
        .old_links(before, MOST_TITLES)
        .await?;
    let mut count = Count::default();
    for id in due {
        let title = app.database.begin().await?.title(id).await?;
        let Some(title) = title else {
            continue;
        };
        let done = refresh_links(&app, &title, usize::MAX).await;
        count.note((&app, id), done).await?;
        if count.in_a_row == MOST_IN_A_ROW {
            tracing::warn!("{MOST_IN_A_ROW} titles in a row had no answer: the rest wait");
            break;
        }
    }
    if count.failed > 0 {
        let text = format!(
            "{} titles failed and wait a day, {} were refreshed",
            count.failed, count.done
        );
        return Err(Failed::Told(text));
    }
    Ok(format!("{} titles refreshed", count.done))
}

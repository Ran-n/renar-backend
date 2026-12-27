/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:56.760386
+ Revised: 	2026/12/27 21:29:37.605088
*/

//! Writing a change on an entry, and on its watches what the change says about them.

use chrono::Utc;
use renar_api_shared::{ApiError, Given};
use renar_api_titles::{Synced, pages_total};
use renar_model_library::{Status, finished};
use renar_model_titles::Kind;
use renar_platform_database::library::{Kept, Moment, Origin, Scope};
use renar_platform_database::{Entry, Work};

use super::wanted::Changes;
use crate::edition::Chosen;
use crate::finishing::leave_the_rest;
use crate::fitting::status_after_reading;
use crate::owned::NOT_FOUND;

fn over<T>(given: &Given<T>, kept: &mut Option<T>)
where
    T: Clone,
{
    match given {
        Given::Value(value) => *kept = Some(value.clone()),
        Given::Null => *kept = None,
        Given::Absent => {}
    }
}

/// The status the change gives: the one it names, or the one that reading a page of a planned
/// book means.
fn status_of(entry: &Entry, changes: &Changes) -> Option<Status> {
    let has_read = changes.pages_read.is_some_and(|pages| pages > 0);
    changes.status.or_else(|| {
        let begins = status_after_reading(entry.status);
        (entry.title.kind == Kind::Book && has_read && begins != entry.status).then_some(begins)
    })
}

/// Whether the change says that its owner watched, began or read further. A finished book keeps
/// the date it was finished; the status it has, or a count it has, sent again, is no new watch.
fn moves_on(entry: &Entry, changes: &Changes, status: Option<Status>) -> bool {
    let is_finished_book = entry.title.kind == Kind::Book && entry.status == Status::Completed;
    if is_finished_book && status.is_none_or(|status| status == Status::Completed) {
        return false;
    }
    let is_new_status = status.is_some_and(|status| {
        matches!(status, Status::Watching | Status::Completed) && status != entry.status
    });
    let season = match changes.current_season {
        Given::Value(season) => Some(Some(season)),
        Given::Null => Some(None),
        Given::Absent => None,
    };
    let episode = match changes.current_episode {
        Given::Value(episode) => Some(Some(episode)),
        Given::Null => Some(None),
        Given::Absent => None,
    };
    is_new_status
        || changes
            .episodes_watched
            .is_some_and(|count| count != entry.episodes_watched)
        || changes
            .pages_read
            .is_some_and(|pages| pages != entry.pages_read)
        || season.is_some_and(|season| season != entry.current_season)
        || episode.is_some_and(|episode| episode != entry.current_episode)
}

/// What the entry holds after the fields are written.
fn written(entry: &Entry, changes: &Changes, status: Option<Status>) -> Kept {
    let mut kept = Kept::of(entry);
    over(&changes.url, &mut kept.url);
    over(&changes.notes, &mut kept.notes);
    over(&changes.current_season, &mut kept.current_season);
    over(&changes.current_episode, &mut kept.current_episode);
    over(&changes.edition_pages, &mut kept.edition_pages);
    kept.status = status.unwrap_or(kept.status);
    kept.episodes_watched = changes.episodes_watched.unwrap_or(kept.episodes_watched);
    kept.pages_read = changes.pages_read.unwrap_or(kept.pages_read);
    kept.is_favorite = changes.is_favorite.unwrap_or(kept.is_favorite);
    kept
}

/// The season and episode that a count of watched episodes stands for.
async fn place_of_count(work: &mut Work, entry: &Entry, kept: &mut Kept) -> Result<(), ApiError> {
    let Ok(count @ 1..) = usize::try_from(kept.episodes_watched) else {
        return Ok(());
    };
    let mut episodes = work.episodes_of(&[entry.title.id]).await?;
    let episodes = episodes.remove(&entry.title.id).unwrap_or_default();
    if let Some(last) = episodes.get(count.min(episodes.len()).wrapping_sub(1)) {
        kept.current_season = Some(last.season);
        kept.current_episode = Some(last.number);
    }
    Ok(())
}

/// A finished book has been read whole.
async fn finish_pages(work: &mut Work, entry: &Entry, kept: &mut Kept) -> Result<(), ApiError> {
    if kept.status != Status::Completed {
        return Ok(());
    }
    let edition = match kept.edition_id {
        Some(id) => work.edition(id).await?,
        None => None,
    };
    let edition_pages = edition.and_then(|edition| edition.page_count);
    let total = pages_total((kept.edition_pages, edition_pages, entry.title.page_count));
    kept.pages_read = finished(kept.pages_read, total);
    Ok(())
}

/// Marks every episode of a finished series that was shown.
async fn mark_shown(work: &mut Work, entry: &Entry, moment: &Moment) -> Result<(), ApiError> {
    let shown = work.shown_list(entry.title.id).await?;
    if shown.is_empty() {
        return Ok(());
    }
    let moment = Moment {
        origin: Origin::Bulk,
        place: work.last_place(entry.id).await?,
        ..moment.clone()
    };
    work.mark_episodes(entry.id, (&shown, &moment)).await?;
    let entry = work.entry(entry.id.into()).await?.ok_or(NOT_FOUND)?;
    Ok(work.follow_watches(&entry).await?)
}

/// Keeps the watches of a film or book as a whole in step with a change of status.
async fn follow_status(
    work: &mut Work,
    (before, status): (&Entry, Status),
    moment: &Moment,
) -> Result<(), ApiError> {
    let at = (before.id, Scope::Whole);
    let is_watch = matches!(status, Status::Watching | Status::Completed);
    if before.title.kind != Kind::Series && is_watch {
        if before.status == Status::WantToWatch {
            work.watch_what_was_graded(before.id, moment).await?;
        }
        // Finishing what was in progress: its first watch is the moment of finishing.
        if before.status == Status::Watching && status == Status::Completed {
            let newest = work.latest_event(at).await?;
            if let Some(newest) = newest.filter(|event| event.is_initial == Some(true)) {
                work.move_event(newest.id, (moment.at, moment.utc_offset))
                    .await?;
            }
        }
        if work.latest_event(at).await?.is_none() {
            work.add_first_watch(before.id, moment).await?;
        }
    }
    // Back to "want to watch": the title as a whole was never watched.
    if status == Status::WantToWatch && before.status != Status::WantToWatch {
        work.delete_whole_events(before.id).await?;
        let now = work.entry(before.id.into()).await?.ok_or(NOT_FOUND)?;
        work.reset_last_watched(&now).await?;
        work.clear_rating(before.id).await?;
    }
    Ok(())
}

/// Marks a series as its owner finished it. Whatever they say of an entry ends the waiting for
/// seasons that an earlier word of theirs began.
async fn finish_series(
    work: &mut Work,
    (before, changes, status): (&Entry, &Changes, Option<Status>),
    (synced, moment): (Synced, &Moment),
) -> Result<(), ApiError> {
    if before.title.kind != Kind::Series || (status, changes.episodes_watched) == (None, None) {
        return Ok(());
    }
    work.await_no_seasons(before.id).await?;
    if status == Some(Status::Completed) && changes.episodes_watched.is_none() {
        leave_the_rest(work, (before, moment), synced).await?;
        mark_shown(work, before, moment).await?;
    }
    Ok(())
}

/// Applies the change to a held entry; `synced` says whether every season of a finished series is
/// known. Whether it changed the status.
pub async fn apply(
    work: &mut Work,
    before: Entry,
    (changes, edition, synced): (&Changes, Option<Chosen>, Synced),
    moment: &Moment,
) -> Result<bool, ApiError> {
    let status = status_of(&before, changes);
    let moves_on = moves_on(&before, changes, status);
    if let Some(edition) = edition {
        work.choose_edition(before.id, (before.title.id, edition))
            .await?;
    }
    let chosen = work.entry(before.id.into()).await?.ok_or(NOT_FOUND)?;
    let mut kept = written(&chosen, changes, status);
    let names_place = ["current_season", "current_episode"]
        .iter()
        .any(|name| changes.present.contains(name));
    if changes.episodes_watched.is_some() && !names_place {
        place_of_count(work, &chosen, &mut kept).await?;
    }
    finish_pages(work, &chosen, &mut kept).await?;
    work.save_entry(&chosen, &kept).await?;
    finish_series(work, (&before, changes, status), (synced, moment)).await?;
    if let Some(status) = status {
        follow_status(work, (&before, status), moment).await?;
    }
    if moves_on {
        work.stamp_now(before.id, Utc::now()).await?;
    }
    match changes.rating {
        Given::Value(rating) => work.grade((before.id, Scope::Whole), Some(rating)).await?,
        Given::Null => work.grade((before.id, Scope::Whole), None).await?,
        Given::Absent => {}
    }
    Ok(status.is_some())
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.060160
+ Revised: 	2026/12/28 10:02:09.584331
*/

//! Where someone is with a series, by the episodes an import brought.

use chrono::Utc;
use renar_model_library::{Cause, Standing, Status, has_ended};
use renar_platform_database::library::{Kept, Marked};
use renar_platform_database::{Entry, Work};

use crate::refusal::Refusal;

/// Counts the episodes an entry has as watched, and finds the last of them. None when none is: then what
/// its owner typed in stays.
async fn count(
    work: &mut Work,
    (entry, kept): (&Entry, &mut Kept),
) -> Result<Option<Marked>, Refusal> {
    let watched = work.watched_numbers(entry.id).await?;
    let Some((season, episode)) = watched.last() else {
        return Ok(None);
    };
    (kept.current_season, kept.current_episode) = (Some(*season), Some(*episode));
    let marked = work.marked(entry.id).await?;
    kept.episodes_watched = marked.watched;
    Ok(Some(marked))
}

/// Writes what an entry is to be, and when it was last watched. Whether it is another now, apart from that
/// date.
async fn keep(work: &mut Work, (entry, kept): (&Entry, &Kept)) -> Result<bool, Refusal> {
    work.save_entry(entry, kept).await?;
    // Nobody knows when it came to be so.
    work.date_latest_status(entry.id, None).await?;
    work.restamp_entry(entry.id).await?;
    Ok(*kept != Kept::of(entry))
}

/// Counts an entry's watched episodes, dates it by its newest watch, and gives it the status that fits: one
/// with every episode watched is caught up, unless its owner dropped or paused it. `kept` is what the entry
/// is to be besides. The caller holds the entry, and calls this in the transaction that wrote the watches. An
/// import has no clock but the server's, so it goes by UTC. Whether the entry is another now.
pub async fn settle(work: &mut Work, entry: &Entry, mut kept: Kept) -> Result<bool, Refusal> {
    if let Some(marked) = count(work, (entry, &mut kept)).await? {
        let shown = work
            .shown_episodes(entry.title.id, Utc::now().date_naive())
            .await?;
        let standing = Standing {
            status: kept.status,
            watched: marked.watched,
            specials: marked.specials,
            unlisted: marked.unlisted,
            total: shown.or(entry.title.total_episodes),
            is_airing: !has_ended(entry.title.show_status.as_deref()),
        };
        let is_left = matches!(kept.status, Status::Dropped | Status::Paused);
        if standing.has_seen_all(Cause::Marking) && !is_left {
            kept.status = standing.caught_up();
        }
    }
    keep(work, (entry, &kept)).await
}

/// The same without the status, which its owner chose.
pub async fn recount(work: &mut Work, entry: &Entry) -> Result<bool, Refusal> {
    let mut kept = Kept::of(entry);
    count(work, (entry, &mut kept)).await?;
    keep(work, (entry, &kept)).await
}

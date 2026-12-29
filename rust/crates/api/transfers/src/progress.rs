/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.060160
+ Revised: 	2026/12/29 19:45:26.408460
*/

//! Where someone is with a series, by the episodes an import brought.

use chrono::Utc;
use renar_model_library::{Cause, Standing, Status, has_ended};
use renar_platform_database::library::{Kept, Marked};
use renar_platform_database::{Entry, Work};

use crate::refusal::Refusal;

/// Whether this import made an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// It did: others know nothing of it yet.
    New,
    /// It was there.
    There,
}

impl From<bool> for Found {
    fn from(is_new: bool) -> Self {
        if is_new { Self::New } else { Self::There }
    }
}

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
    let today = Utc::now().date_naive();
    let marked = work.marked(entry.id, today).await?;
    kept.episodes_watched = marked.watched;
    Ok(Some(marked))
}

/// Writes what an entry is to be, and when it was last watched. Whether it is another now, apart from that
/// date.
async fn keep(
    work: &mut Work,
    (entry, kept): (&Entry, &Kept),
    found: Found,
) -> Result<bool, Refusal> {
    work.save_entry(entry, kept).await?;
    // Nobody knows when it came to be so.
    work.date_latest_status(entry.id, None).await?;
    work.restamp_entry(entry.id).await?;
    match found {
        Found::New => work.keep_first_status(entry.id).await?,
        Found::There => work.keep_shown_status(entry).await?,
    }
    Ok(*kept != Kept::of(entry))
}

/// Counts an entry's watched episodes, dates it by its newest watch, and gives it the status that fits: one
/// with every episode watched is caught up, unless its owner dropped or paused it. `kept` is what the entry
/// is to be besides. The caller holds the entry, and calls this in the transaction that wrote the watches. An
/// import has no clock but the server's, so it goes by UTC. Whether the entry is another now.
pub async fn settle(
    work: &mut Work,
    entry: &Entry,
    (mut kept, found): (Kept, Found),
) -> Result<bool, Refusal> {
    if let Some(marked) = count(work, (entry, &mut kept)).await? {
        let shown = work
            .shown_episodes(
                (entry.title.id, Some(entry.user_id)),
                Utc::now().date_naive(),
            )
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
    keep(work, (entry, &kept), found).await
}

/// The same without the status, which its owner chose.
pub async fn recount(work: &mut Work, entry: &Entry) -> Result<bool, Refusal> {
    let mut kept = Kept::of(entry);
    count(work, (entry, &mut kept)).await?;
    keep(work, (entry, &kept), Found::There).await
}

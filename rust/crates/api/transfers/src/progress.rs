/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.060160
+ Revised: 	2026/12/28 04:21:22.580412
*/

//! Where someone is with a series, by the episodes an import brought.

use renar_model_library::{Standing, Status, has_ended};
use renar_platform_database::library::Kept;
use renar_platform_database::{Entry, Work};

use crate::refusal::Refusal;

/// Counts an entry's watched episodes and gives it the status that fits: one with every episode
/// watched is caught up, unless its owner dropped or paused it. `kept` is what the entry is to be
/// besides. The caller holds the entry.
pub async fn settle(work: &mut Work, entry: &Entry, mut kept: Kept) -> Result<(), Refusal> {
    let watched = work.watched_numbers(entry.id).await?;
    if let Some((season, episode)) = watched.last() {
        (kept.current_season, kept.current_episode) = (Some(*season), Some(*episode));
        let marked = work.marked(entry.id).await?;
        kept.episodes_watched = marked.watched;
        let shown = work.shown_episodes(entry.title.id).await?;
        let standing = Standing {
            status: kept.status,
            watched: marked.watched,
            specials: marked.specials,
            unlisted: marked.unlisted,
            total: shown.or(entry.title.total_episodes),
            is_airing: !has_ended(entry.title.show_status.as_deref()),
        };
        if standing.has_seen_all() && !matches!(kept.status, Status::Dropped | Status::Paused) {
            kept.status = standing.caught_up();
        }
    }
    work.save_entry(entry, &kept).await?;
    // Nobody knows when it came to be so.
    work.date_latest_status(entry.id, None).await?;
    Ok(())
}

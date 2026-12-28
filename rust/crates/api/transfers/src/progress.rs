/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.060160
+ Revised: 	2026/12/28 08:29:10.230777
*/

//! Where someone is with a series, by the episodes an import brought.

use chrono::Utc;
use renar_model_library::{Cause, Standing, Status, has_ended};
use renar_platform_database::library::Kept;
use renar_platform_database::{Entry, Work};

use crate::refusal::Refusal;

/// Counts an entry's watched episodes and gives it the status that fits: one with every episode
/// watched is caught up, unless its owner dropped or paused it. `kept` is what the entry is to be
/// besides. The caller holds the entry. An import has no clock but the server's, so it goes by UTC.
pub async fn settle(work: &mut Work, entry: &Entry, mut kept: Kept) -> Result<(), Refusal> {
    let watched = work.watched_numbers(entry.id).await?;
    if let Some((season, episode)) = watched.last() {
        (kept.current_season, kept.current_episode) = (Some(*season), Some(*episode));
        let marked = work.marked(entry.id).await?;
        kept.episodes_watched = marked.watched;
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
    work.save_entry(entry, &kept).await?;
    // Nobody knows when it came to be so.
    work.date_latest_status(entry.id, None).await?;
    Ok(())
}

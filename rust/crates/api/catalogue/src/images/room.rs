/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.644952
+ Revised: 	2026/12/25 21:08:14.178655
*/

//! Whether there is room to keep one more picture. Beyond it pictures are passed on all the same,
//! and nothing that is kept is taken away.

use std::sync::atomic::{AtomicU64, Ordering};

use renar_api_shared::{ApiError, App, Call, aside};

use super::memory::Memory;

const GB: u64 = 1024 * 1024 * 1024;
/// The most all catalogue pictures together may take.
const MOST: u64 = 5 * GB;
/// What the disk must still have free: the database and the backups are on it too.
const LEAST_FREE: u64 = 3 * GB;

const fn fits((kept, size): (u64, u64), free: u64) -> bool {
    kept.saturating_add(size) <= MOST && free.saturating_sub(size) >= LEAST_FREE
}

/// The bytes the disk has free. None when it can't be told, so that it is never filled up unseen.
async fn free_space(app: &App) -> Result<u64, ApiError> {
    let pictures = app.pictures.clone();
    let free = aside(move || pictures.free_space()).await?;
    Ok(free.unwrap_or_else(|error| {
        tracing::error!("the free disk space can't be told, no new picture is kept: {error}");
        0
    }))
}

/// The bytes kept so far: asked of the database once, and counted from then on.
async fn kept(app: &App, memory: &Memory) -> Result<u64, ApiError> {
    let ask = || async {
        let size = app.database.begin().await?.external_pictures_size().await?;
        let size = u64::try_from(size).unwrap_or_default();
        Ok::<_, ApiError>(AtomicU64::new(size))
    };
    let kept = memory.kept.get_or_try_init(ask).await?;
    Ok(kept.load(Ordering::Relaxed))
}

/// Whether a picture of this size, which the caller caused to be fetched, is to be kept.
///
/// # Errors
///
/// When the database fails.
pub async fn is_there(call: &Call, size: u64) -> Result<bool, ApiError> {
    let app = &call.app;
    let memory = app.memory::<Memory>();
    if !fits((kept(app, &memory).await?, size), free_space(app).await?) {
        tracing::warn!("there is no room for more catalogue pictures: one is passed on only");
        return Ok(false);
    }
    let address = app.client_ip(&call.asked);
    let is_exempt = app.site().exempt_ips.contains(&address);
    if !is_exempt && !memory.fetches.keep(&address, size) {
        tracing::warn!("{address} had as much kept in an hour as it may: one is passed on only");
        return Ok(false);
    }
    Ok(true)
}

/// Counts a picture that was kept.
pub fn take(app: &App, size: u64) {
    if let Some(kept) = app.memory::<Memory>().kept.get() {
        kept.fetch_add(size, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{GB, LEAST_FREE, MOST, fits};

    #[test]
    fn a_picture_fits_while_the_total_and_the_disk_allow_it() {
        assert!(fits((MOST - 10, 10), 100 * GB));
        assert!(!fits((MOST - 10, 11), 100 * GB));
        assert!(fits((0, 10), LEAST_FREE + 10));
        assert!(!fits((0, 11), LEAST_FREE + 10));
        assert!(!fits((0, 1), 0));
    }
}

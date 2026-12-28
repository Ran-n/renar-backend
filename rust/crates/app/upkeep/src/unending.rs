/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:41:29.717187
+ Revised: 	2026/12/28 04:41:29.717187
*/

//! Work that never ends by itself, and must not end by a mistake either.

use std::panic::AssertUnwindSafe;
use std::time::Duration;

use futures_util::FutureExt;

/// How long it waits before it begins again, so that one that fails at once doesn't fill the log.
const PAUSE: Duration = Duration::from_secs(10);

/// Does something for ever. When it panics, or ends all the same, that is logged and it is begun anew
/// after a pause: without this, one mistake would stop it until the server is started again.
pub async fn unending<F: Future<Output = ()>>(what: &str, begin: impl Fn() -> F) {
    loop {
        let work = AssertUnwindSafe(async { begin().await });
        let how = match work.catch_unwind().await {
            Ok(()) => "ended",
            Err(_) => "panicked",
        };
        tracing::error!("{what} {how}, and begins again in {} s", PAUSE.as_secs());
        tokio::time::sleep(PAUSE).await;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::time::timeout;

    use super::{PAUSE, unending};

    /// Panics the first time and ends the second.
    async fn mistaken(turn: u32) {
        assert_ne!(turn, 1, "a mistake");
        if turn > 2 {
            std::future::pending::<()>().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_panics_or_ends_begins_again_after_a_pause() {
        let begun = Cell::new(0);
        let mut work = Box::pin(unending("a test", || {
            begun.set(begun.get() + 1);
            mistaken(begun.get())
        }));
        for (wait, turns) in [(PAUSE / 2, 1), (PAUSE, 2), (PAUSE, 3), (PAUSE * 9, 3)] {
            let ended = timeout(wait, &mut work).await;
            assert!(ended.is_err(), "it never ends");
            assert_eq!(begun.get(), turns);
        }
    }
}

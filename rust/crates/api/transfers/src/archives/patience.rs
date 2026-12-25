/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:57.870520
+ Revised: 	2026/12/25 19:45:11.723102
*/

//! How long the server bears with an archive: a minute, and not once it is told to stop.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use crate::limits::LONGEST_READING_S;
use crate::refusal::Refusal;

/// The time an archive has left.
#[derive(Debug, Clone)]
pub struct Patience {
    until: Instant,
    given_up: Arc<AtomicBool>,
}

/// Tells the thread that reads that nobody waits for it any more: its request or its import was
/// dropped, as happens when the server stops.
struct GiveUp(Arc<AtomicBool>);

impl Drop for GiveUp {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Patience {
    /// So much time from now on.
    #[must_use]
    pub fn of(time: Duration) -> Self {
        Self {
            until: Instant::now() + time,
            given_up: Arc::default(),
        }
    }

    /// # Errors
    ///
    /// When there is no time left.
    pub fn check(&self) -> Result<(), Refusal> {
        if self.given_up.load(Ordering::Relaxed) {
            Err(Refusal::Stopping)
        } else if Instant::now() >= self.until {
            tracing::warn!("an archive took too long to read");
            Err(Refusal::TooLarge)
        } else {
            Ok(())
        }
    }

    /// What a failure to read comes from: the archive, unless the time was up.
    #[must_use]
    pub fn blame(&self, error: &io::Error) -> Refusal {
        self.check().err().unwrap_or_else(|| {
            tracing::info!("an archive can't be read: {:?}", error.kind());
            Refusal::Damaged
        })
    }
}

/// A file that can't be read any more once the time is up. An archive that makes its reader go
/// back and forth for ever ends here.
#[derive(Debug)]
pub struct Watched<R> {
    file: R,
    patience: Patience,
}

impl<R> Watched<R> {
    /// This file, for so long.
    pub const fn new(file: R, patience: Patience) -> Self {
        Self { file, patience }
    }

    fn check(&self) -> io::Result<()> {
        let too_late = |_| io::Error::other("out of time");
        self.patience.check().map_err(too_late)
    }
}

impl<R: Read> Read for Watched<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.file.read(buffer)
    }
}

impl<R: Seek> Seek for Watched<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.check()?;
        self.file.seek(to)
    }
}

/// Reads an archive on a thread of its own, one of them at a time: each may take most of the
/// memory there is to spare. A reader that panics, as a decoder may on bytes made for it, says the
/// archive is damaged and harms nothing else.
///
/// # Errors
///
/// What the reader gives, or that the time was up.
pub async fn in_turn<T: Send + 'static>(
    turns: &Semaphore,
    read: impl FnOnce(&Patience) -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    let turn = turns.acquire().await;
    let _turn = turn.map_err(|_| Refusal::Stopping)?;
    let patience = Patience::of(Duration::from_secs(LONGEST_READING_S));
    let _give_up = GiveUp(Arc::clone(&patience.given_up));
    let reading = tokio::task::spawn_blocking(move || read(&patience));
    reading.await.unwrap_or_else(|error| {
        if error.is_cancelled() {
            return Err(Refusal::Stopping);
        }
        tracing::warn!("the reader of an archive panicked: the file is taken for damaged");
        Err(Refusal::Damaged)
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::Semaphore;

    use super::{Patience, in_turn};
    use crate::refusal::Refusal;

    #[test]
    fn a_reader_out_of_time_is_told_so() {
        let refused = Patience::of(Duration::ZERO).check();
        assert!(matches!(refused, Err(Refusal::TooLarge)), "{refused:?}");
        assert!(Patience::of(Duration::from_mins(1)).check().is_ok());
    }

    #[tokio::test]
    async fn a_reader_that_panics_only_costs_its_own_file() {
        let turns = Semaphore::new(1);
        let read = in_turn(&turns, |_| -> Result<(), Refusal> { panic!("on purpose") }).await;
        assert!(matches!(read, Err(Refusal::Damaged)), "{read:?}");
        assert_eq!(in_turn(&turns, |_| Ok(7)).await.expect("the next one"), 7);
    }

    fn wait_for_the_end(patience: &Patience) {
        while patience.check().is_ok() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[tokio::test]
    async fn a_reader_nobody_waits_for_ends() {
        let turns = Semaphore::new(1);
        let (ended, end) = std::sync::mpsc::channel();
        let reading = in_turn(&turns, move |patience| {
            wait_for_the_end(patience);
            ended.send(()).expect("the test waits");
            Ok(())
        });
        let waited = tokio::time::timeout(Duration::from_millis(50), reading).await;
        assert!(waited.is_err(), "it doesn't end by itself");
        end.recv_timeout(Duration::from_secs(10)).expect("it ended");
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 06:30:08.852017
+ Revised: 	2026/12/28 06:30:08.852017
*/

//! The daily look at the pictures that were left behind: a server that was stopped, or a deletion that
//! failed, leaves a row that hangs nowhere, or a file without a row, and nothing else looks for either.
//!
//! Each picture is looked at again under its lock (`Work::hold_picture`), so one that somebody stores
//! or hangs up at that moment stays.

use super::aside;
use crate::{ApiError, App};

/// How many rows, and how many files, are looked at in one go.
const AT_ONCE: u16 = 1000;

/// What was left behind and is gone now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swept {
    /// Pictures that hung nowhere.
    pub unhung: usize,
    /// Files that the database didn't know.
    pub unknown: usize,
}

impl App {
    /// Deletes the pictures that hang nowhere, and the files that no picture has.
    ///
    /// # Errors
    ///
    /// When the database fails. What was deleted until then stays so.
    pub async fn sweep_pictures(&self) -> Result<Swept, ApiError> {
        // A database without any isn't the one of these files, or not yet: they are copied to a new
        // server before the dump is restored there.
        let knows_pictures = self.database.has_pictures().await?;
        let unhung = self.sweep_rows().await?;
        let unknown = if knows_pictures {
            self.sweep_files().await?
        } else {
            0
        };
        Ok(Swept { unhung, unknown })
    }

    async fn sweep_rows(&self) -> Result<usize, ApiError> {
        let (mut after, mut gone) = (0, 0);
        while let Some((last, unhung)) = self.database.unhung_pictures(after, AT_ONCE).await? {
            after = last;
            gone += self.drop_pictures(unhung).await;
        }
        Ok(gone)
    }

    async fn sweep_files(&self) -> Result<usize, ApiError> {
        let pictures = self.pictures.clone();
        let mut listing = aside(move || pictures.listing()).await?;
        let mut gone = 0;
        loop {
            let read = move || {
                let hashes = listing.next(AT_ONCE.into());
                (listing, hashes)
            };
            let hashes;
            (listing, hashes) = aside(read).await?;
            if hashes.is_empty() {
                return Ok(gone);
            }
            for hash in self.database.unknown_pictures(&hashes).await? {
                gone += usize::from(self.drop_unknown(hash).await?);
            }
        }
    }

    /// Deletes a file, unless it is somebody's by now or about to be.
    async fn drop_unknown(&self, hash: String) -> Result<bool, ApiError> {
        let Some(held) = self.database.hold_unknown_picture(&hash).await? else {
            return Ok(false);
        };
        let pictures = self.pictures.clone();
        aside(move || pictures.delete(&hash)).await?;
        held.release().await?;
        Ok(true)
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:23:35.497225
+ Revised: 	2026/12/26 00:23:35.497225
*/

//! An answer too large for the memory, given piece by piece as it comes.

use std::io;

use reqwest::Method;

use crate::{Client, Extras, Unanswered};

/// Why a body wasn't taken whole. What was given of it until then is worth nothing.
#[derive(Debug, thiserror::Error)]
pub enum NotTaken {
    /// The service didn't answer, or not to the end.
    #[error(transparent)]
    Unanswered(#[from] Unanswered),
    /// It answered with this status.
    #[error("HTTP {0}")]
    Refused(u16),
    /// Whoever takes the pieces failed, such as a full disk.
    #[error("{0}")]
    Taker(#[from] io::Error),
}

impl Client {
    /// `GET`, whose body goes to `take` in pieces and is never whole in memory.
    ///
    /// # Errors
    ///
    /// [`NotTaken`], also for a status that isn't a success.
    pub async fn get_in_pieces(
        &self,
        address: &str,
        extras: Extras<'_>,
        mut take: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), NotTaken> {
        let request = self.asking(Method::GET, address, extras);
        let mut answer = request.send().await.map_err(Unanswered::from)?;
        if !answer.status().is_success() {
            return Err(NotTaken::Refused(answer.status().as_u16()));
        }
        let mut taken = 0;
        while let Some(piece) = answer.chunk().await.map_err(Unanswered::from)? {
            taken += piece.len();
            if taken > self.most {
                return Err(Unanswered::TooLarge(self.most).into());
            }
            take(&piece)?;
        }
        Ok(())
    }
}

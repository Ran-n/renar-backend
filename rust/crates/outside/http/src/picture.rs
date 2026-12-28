/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.798919
+ Revised: 	2026/12/28 08:29:12.322940
*/

//! Fetching a picture.

use bytes::Bytes;

use crate::{Client, Extras, Reply, Unanswered};

/// Why there is no picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPicture {
    /// The service has none there: asking again soon is no use.
    Missing,
    /// It has one too large to keep. That is no use either.
    TooLarge,
    /// The service failed.
    Refused,
    /// It didn't answer.
    NotReached,
}

/// The bytes of an answer that should be a picture. `what` is for the log.
///
/// # Errors
///
/// When it isn't one.
pub fn picture_of(what: &str, answer: Result<Reply, Unanswered>) -> Result<Bytes, NoPicture> {
    match answer {
        Ok(reply) if reply.status == 200 => Ok(reply.body),
        Ok(reply) if reply.status == 404 => Err(NoPicture::Missing),
        Ok(reply) => {
            tracing::warn!("{what} answered HTTP {}", reply.status);
            Err(NoPicture::Refused)
        }
        Err(error @ Unanswered::TooLarge(_)) => {
            tracing::warn!("{what} isn't kept: {error}");
            Err(NoPicture::TooLarge)
        }
        Err(error) => {
            tracing::warn!("{what} can't be fetched: {error}");
            Err(NoPicture::NotReached)
        }
    }
}

impl Client {
    /// The picture at an address.
    ///
    /// # Errors
    ///
    /// When there is none to be had.
    pub async fn picture(&self, address: &str) -> Result<Bytes, NoPicture> {
        let what = format!("the picture {address}");
        picture_of(&what, self.get(address, Extras::default()).await)
    }

    /// The picture at `base` and `path`, tried again when that may help. `service` is for the log.
    ///
    /// # Errors
    ///
    /// When there is none to be had.
    pub async fn picture_insisting(
        &self,
        (service, base, path): (&str, &str, &str),
    ) -> Result<Bytes, NoPicture> {
        let asked = self.get_insisting((service, base, path), Extras::default());
        picture_of(&format!("the picture {base}{path}"), asked.await)
    }
}

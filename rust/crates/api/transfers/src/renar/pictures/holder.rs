/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.877193
+ Revised: 	2026/12/25 19:45:12.562760
*/

//! What a picture hangs on: the account, an entry of its library, or an episode of one.

use renar_platform_database::library::Slot;
use renar_platform_database::{Entry, OwnPicture, Work};

use super::slots::Place;
use crate::refusal::Refusal;

/// What a picture goes on, held until the transaction ends.
pub struct Holder {
    place: Place,
    entry: Option<Entry>,
    /// Whether it has no picture yet.
    pub is_free: bool,
}

impl Holder {
    /// Holds it. None when it is gone.
    pub async fn held(
        work: &mut Work,
        (user, place): (i32, Place),
    ) -> Result<Option<Self>, Refusal> {
        let Some(entry) = place.entry() else {
            let own = work.hold_own_pictures(user).await?;
            return Ok(own.map(|own| Self {
                place,
                entry: None,
                is_free: match place {
                    Place::Avatar => !own.avatar,
                    _ => !own.background,
                },
            }));
        };
        let Some(entry) = work.lock_entry(entry).await? else {
            return Ok(None);
        };
        let is_free = match place {
            Place::Poster(_) => entry.poster_hash.is_none(),
            Place::Backdrop(_) => entry.backdrop_hash.is_none(),
            _ => {
                let pictured = work.pictured_episodes(&[entry.id]).await?;
                let mut pictured = pictured.into_iter();
                !pictured.any(|(id, season, episode)| place == Place::Still(id, (season, episode)))
            }
        };
        Ok(Some(Self {
            place,
            entry: Some(entry),
            is_free,
        }))
    }

    /// Hangs up a kept picture.
    pub async fn hang(&self, work: &mut Work, (user, picture): (i32, i32)) -> Result<(), Refusal> {
        let own = match self.place {
            Place::Avatar => OwnPicture::Avatar,
            Place::Background => OwnPicture::Background,
            Place::Poster(_) => return self.replace(work, (Slot::Poster, picture)).await,
            Place::Backdrop(_) => return self.replace(work, (Slot::Backdrop, picture)).await,
            Place::Still(entry, episode) => {
                work.set_still(entry, (episode, picture)).await?;
                return Ok(());
            }
        };
        Ok(work.set_own_picture(user, own, Some(picture)).await?)
    }

    /// Puts it in place of one of the title's.
    async fn replace(&self, work: &mut Work, (slot, picture): (Slot, i32)) -> Result<(), Refusal> {
        if let Some(entry) = &self.entry {
            work.set_entry_picture(entry, (slot, Some(picture))).await?;
        }
        Ok(())
    }
}

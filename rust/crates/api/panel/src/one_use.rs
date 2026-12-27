/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.791674
+ Revised: 	2026/12/27 23:59:17.629618
*/

//! Random tokens that are good once, for a while.
//!
//! They live in memory: after a restart a phone only asks or scans again.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use data_encoding::BASE64URL_NOPAD;

/// The most held at once, so a flood can't fill the memory.
const MOST: usize = 1000;

struct Held<O> {
    token: String,
    owner: O,
    until: Instant,
}

/// Tokens and whose they are, the oldest first.
pub struct OneUse<O>(Mutex<Vec<Held<O>>>);

impl<O> Default for OneUse<O> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

/// A token of this many random bytes, in letters that an address can hold.
#[must_use]
pub fn random_token<const BYTES: usize>() -> String {
    BASE64URL_NOPAD.encode(&rand::random::<[u8; BYTES]>())
}

impl<O> OneUse<O> {
    fn held(&self) -> MutexGuard<'_, Vec<Held<O>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds a token for its owner; false when there is no room.
    pub fn hold(&self, (token, owner): (&str, O), lasts: Duration, now: Instant) -> bool {
        let mut held = self.held();
        held.retain(|one| one.until > now);
        if held.len() >= MOST {
            return false;
        }
        held.push(Held {
            token: token.to_owned(),
            owner,
            until: now + lasts,
        });
        true
    }

    /// Whose a token is, if it is still good. It isn't any more after this.
    pub fn take(&self, token: &str, now: Instant) -> Option<O> {
        let mut held = self.held();
        let place = held.iter().position(|one| one.token == token)?;
        let one = held.remove(place);
        (one.until > now).then_some(one.owner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LASTS: Duration = Duration::from_mins(1);

    #[test]
    fn a_token_is_good_once_and_for_a_while() {
        let (tokens, start) = (OneUse::<i32>::default(), Instant::now());
        assert!(tokens.hold(("a", 1), LASTS, start) && tokens.hold(("b", 2), LASTS, start));
        assert_eq!(tokens.take("a", start), Some(1));
        assert_eq!(tokens.take("a", start), None);
        assert_eq!(tokens.take("b", start + LASTS), None);
        assert_eq!(tokens.take("c", start), None);
    }

    #[test]
    fn a_flood_leaves_no_room_until_it_is_over() {
        let (tokens, start) = (OneUse::<i32>::default(), Instant::now());
        for owner in (0..).take(MOST) {
            assert!(tokens.hold((&owner.to_string(), owner), LASTS, start));
        }
        assert!(!tokens.hold(("one more", -1), LASTS, start));
        assert!(tokens.hold(("one more", -1), LASTS, start + LASTS));
    }

    #[test]
    fn tokens_are_as_long_as_they_say() {
        assert_eq!(random_token::<16>().len(), 22);
        assert_ne!(random_token::<32>(), random_token::<32>());
    }
}

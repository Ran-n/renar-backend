/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.791674
+ Revised: 	2026/12/26 01:26:05.261369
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
pub struct OneUse<O = i32>(Mutex<Vec<Held<O>>>);

impl<O> Default for OneUse<O> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

/// How the tokens of one kind are kept.
#[derive(Debug, Clone, Copy)]
pub struct Terms {
    /// How long one is good.
    pub lasts: Duration,
    /// How many one owner may hold: a new one drops the oldest past that.
    pub each: usize,
}

/// A token of this many random bytes, in letters that an address can hold.
#[must_use]
pub fn random_token<const BYTES: usize>() -> String {
    BASE64URL_NOPAD.encode(&rand::random::<[u8; BYTES]>())
}

impl<O: PartialEq> OneUse<O> {
    fn held(&self) -> MutexGuard<'_, Vec<Held<O>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds a token for its owner; false when there is no room.
    pub fn hold(&self, (token, owner): (&str, O), terms: Terms, now: Instant) -> bool {
        let mut held = self.held();
        held.retain(|one| one.until > now);
        let own = held.iter().filter(|one| one.owner == owner).count();
        let mut extra = (own + 1).saturating_sub(terms.each);
        held.retain(|one| {
            let is_dropped = extra > 0 && one.owner == owner;
            extra -= usize::from(is_dropped);
            !is_dropped
        });
        if held.len() >= MOST {
            return false;
        }
        held.push(Held {
            token: token.to_owned(),
            owner,
            until: now + terms.lasts,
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

    const TERMS: Terms = Terms {
        lasts: Duration::from_mins(1),
        each: 2,
    };

    #[test]
    fn a_token_is_good_once_and_for_a_while() {
        let (tokens, start) = (OneUse::<i32>::default(), Instant::now());
        assert!(tokens.hold(("a", 1), TERMS, start) && tokens.hold(("b", 2), TERMS, start));
        assert_eq!(tokens.take("a", start), Some(1));
        assert_eq!(tokens.take("a", start), None);
        assert_eq!(tokens.take("b", start + TERMS.lasts), None);
        assert_eq!(tokens.take("c", start), None);
    }

    #[test]
    fn an_owner_keeps_the_newest_ones() {
        let (tokens, start) = (OneUse::<i32>::default(), Instant::now());
        for token in ["a", "b", "c"] {
            assert!(tokens.hold((token, 1), TERMS, start));
        }
        assert!(tokens.hold(("d", 2), TERMS, start));
        let taken = ["a", "b", "c", "d"].map(|token| tokens.take(token, start));
        assert_eq!(taken, [None, Some(1), Some(1), Some(2)]);
    }

    #[test]
    fn a_flood_leaves_no_room_until_it_is_over() {
        let (tokens, start) = (OneUse::<i32>::default(), Instant::now());
        for owner in (0..).take(MOST) {
            assert!(tokens.hold((&owner.to_string(), owner), TERMS, start));
        }
        assert!(!tokens.hold(("one more", -1), TERMS, start));
        assert!(tokens.hold(("one more", -1), TERMS, start + TERMS.lasts));
    }

    #[test]
    fn tokens_are_as_long_as_they_say() {
        assert_eq!(random_token::<16>().len(), 22);
        assert_ne!(random_token::<32>(), random_token::<32>());
    }
}

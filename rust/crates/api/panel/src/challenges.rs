/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 23:32:34.971704
+ Revised: 	2026/12/27 23:32:34.971704
*/

//! The challenges that paired phones sign.
//!
//! One carries its own proof of being the server's, for whom and since when, so nothing is held for
//! those who only ask: nobody can fill the memory or push out the challenge a phone is using. Only
//! the ones that were signed are remembered, until they would have ended anyway. The key is made at
//! the start, so after a restart a phone only asks again.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use data_encoding::BASE64URL_NOPAD;

const LASTS: Duration = Duration::from_mins(1);
/// The most remembered at once.
const MOST: usize = 1000;
/// Its time in milliseconds and a random number, eight bytes each. The proof follows.
const SAID: usize = 16;
const WHOLE: usize = 32;

type Bytes = [u8; WHOLE];

/// What the server makes and checks challenges with.
pub struct Challenges {
    key: [u8; 32],
    started: Instant,
    /// Those that were used, and since when.
    used: Mutex<HashMap<Bytes, Duration>>,
}

impl Default for Challenges {
    fn default() -> Self {
        Self {
            key: rand::random(),
            started: Instant::now(),
            used: Mutex::default(),
        }
    }
}

impl Challenges {
    fn age(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.started)
    }

    /// The challenge of a phone that says this.
    fn proven(&self, id: i32, said: &[u8]) -> Bytes {
        let mut proof = blake3::Hasher::new_keyed(&self.key);
        proof.update(&id.to_be_bytes()).update(said);
        let mut whole = [0; WHOLE];
        whole[..SAID].copy_from_slice(said);
        whole[SAID..].copy_from_slice(&proof.finalize().as_bytes()[..WHOLE - SAID]);
        whole
    }

    /// Makes one for a phone, whether or not there is such a phone.
    pub fn make(&self, id: i32, now: Instant) -> String {
        let at = u64::try_from(self.age(now).as_millis()).unwrap_or(u64::MAX);
        let mut said = [0; SAID];
        said[..8].copy_from_slice(&at.to_be_bytes());
        said[8..].copy_from_slice(&rand::random::<[u8; 8]>());
        BASE64URL_NOPAD.encode(&self.proven(id, &said))
    }

    /// When a challenge was made, if it was made for this phone.
    fn made(&self, id: i32, whole: &Bytes) -> Option<Duration> {
        let is_ours =
            blake3::Hash::from(self.proven(id, &whole[..SAID])) == blake3::Hash::from(*whole);
        let at = whole.first_chunk().filter(|_| is_ours)?;
        Some(Duration::from_millis(u64::from_be_bytes(*at)))
    }

    /// Uses one up. Whether it was made for this phone, not long ago, and not used yet. Only for a
    /// challenge that the phone's own key signed: it is remembered.
    pub fn take(&self, (challenge, id): (&str, i32), now: Instant) -> bool {
        let whole = BASE64URL_NOPAD.decode(challenge.as_bytes()).ok();
        let Some(whole) = whole.and_then(|whole| Bytes::try_from(whole).ok()) else {
            return false;
        };
        let now = self.age(now);
        let is_good = |made: Duration| now < made + LASTS;
        if !self.made(id, &whole).is_some_and(is_good) {
            return false;
        }
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        used.retain(|_, since| now < *since + LASTS);
        used.len() < MOST && used.insert(whole, now).is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_challenge_is_good_once_for_its_phone_and_for_a_while() {
        let (challenges, start) = (Challenges::default(), Instant::now());
        let [first, second] = [(); 2].map(|()| challenges.make(1, start));
        assert_eq!(first.len(), 43);
        assert!(!challenges.take((&first, 2), start), "another phone's");
        assert!(challenges.take((&first, 1), start));
        assert!(!challenges.take((&first, 1), start), "used");
        assert!(!challenges.take((&second, 1), start + LASTS), "expired");
        assert!(challenges.take((&second, 1), start + LASTS / 2));
    }

    #[test]
    fn a_made_up_challenge_is_never_good() {
        let (challenges, start) = (Challenges::default(), Instant::now());
        let elsewhere = Challenges::default().make(1, start);
        for made_up in ["", "é", "AAAA", &"A".repeat(43), &elsewhere] {
            assert!(!challenges.take((made_up, 1), start), "{made_up}");
        }
    }

    #[test]
    fn those_that_were_used_are_forgotten_and_never_too_many() {
        let (challenges, start) = (Challenges::default(), Instant::now());
        for _ in 0..MOST {
            assert!(challenges.take((&challenges.make(1, start), 1), start));
        }
        assert!(!challenges.take((&challenges.make(1, start), 1), start));
        let later = start + LASTS;
        assert!(challenges.take((&challenges.make(1, later), 1), later));
        let used = challenges.used.lock().expect("nobody failed");
        assert_eq!(used.len(), 1);
    }
}

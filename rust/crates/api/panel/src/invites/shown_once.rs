/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.288715
+ Revised: 	2026/12/25 18:37:36.288715
*/

//! Values that a person must see once, handed from one request to the next.
//!
//! The redirect carries only a random token, and the value waits here under it, because an
//! address stays in logs, in the browser's history and in `Referer` headers.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::one_use::random_token;

const LASTS: Duration = Duration::from_mins(2);
const MOST: usize = 100;

struct Waiting {
    token: String,
    value: String,
    until: Instant,
}

/// What waits to be shown, the oldest first.
#[derive(Default)]
pub struct ShownOnce(Mutex<VecDeque<Waiting>>);

impl ShownOnce {
    /// Holds a value, and gives the token that takes it back.
    pub fn put(&self, value: String) -> String {
        let (token, now) = (random_token::<24>(), Instant::now());
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.until > now);
        while waiting.len() >= MOST {
            waiting.pop_front();
            tracing::warn!("a shown-once value was dropped unseen: the store is full");
        }
        waiting.push_back(Waiting {
            token: token.clone(),
            value,
            until: now + LASTS,
        });
        token
    }

    /// The value of a token, which is then gone.
    pub fn take(&self, token: &str) -> Option<String> {
        let now = Instant::now();
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.until > now);
        let place = waiting.iter().position(|one| one.token == token)?;
        waiting.remove(place).map(|one| one.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_value_is_shown_once_and_for_a_while() {
        let shown = ShownOnce::default();
        let (first, second) = (shown.put("a".to_owned()), shown.put("b".to_owned()));
        assert_eq!(shown.take(&first).as_deref(), Some("a"));
        assert_eq!(shown.take(&first), None);
        tokio::time::advance(LASTS).await;
        assert_eq!(shown.take(&second), None);
    }

    #[test]
    fn the_oldest_makes_room() {
        let shown = ShownOnce::default();
        let tokens: Vec<String> = (0..=MOST).map(|n| shown.put(n.to_string())).collect();
        assert_eq!(shown.take(&tokens[0]), None);
        assert_eq!(shown.take(&tokens[1]).as_deref(), Some("1"));
    }
}

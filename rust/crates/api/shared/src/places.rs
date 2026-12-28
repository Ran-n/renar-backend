/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:45:38.146178
+ Revised: 	2026/12/28 04:43:55.226556
*/

//! Room for so many of something at once, and for fewer of one account's, so that nobody takes it
//! all. Whoever finds none is told so at once: a queue would hold what each of them brought.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How many places each account has.
type Taken = HashMap<i32, usize>;

/// The places there are.
pub(crate) struct Places {
    taken: Arc<Mutex<Taken>>,
    /// The most of one account, and of all.
    most: (usize, usize),
}

/// One of them, free again when this is dropped.
pub(crate) struct Place {
    taken: Arc<Mutex<Taken>>,
    user_id: i32,
}

fn locked(taken: &Mutex<Taken>) -> MutexGuard<'_, Taken> {
    taken.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Places {
    /// So many for one account, and so many for all.
    pub(crate) fn new(most: (usize, usize)) -> Self {
        Self {
            taken: Arc::default(),
            most,
        }
    }

    /// A place for an account, if there is one.
    pub(crate) fn take(&self, user_id: i32) -> Option<Place> {
        let mut taken = locked(&self.taken);
        let (own, all) = (
            taken.get(&user_id).copied().unwrap_or(0),
            taken.values().sum(),
        );
        if own >= self.most.0 || self.most.1 <= all {
            return None;
        }
        taken.insert(user_id, own + 1);
        drop(taken);
        Some(Place {
            taken: Arc::clone(&self.taken),
            user_id,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut taken = locked(&self.taken);
        if let Some(own) = taken.get_mut(&self.user_id) {
            *own -= 1;
            if *own == 0 {
                taken.remove(&self.user_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Places;

    #[test]
    fn one_account_never_takes_every_place() {
        let places = Places::new((2, 3));
        let mut held = vec![
            places.take(1).expect("a first"),
            places.take(1).expect("a second"),
        ];
        assert!(places.take(1).is_none(), "a third of one account");
        held.push(places.take(2).expect("another's"));
        assert!(places.take(3).is_none(), "one more than there are");
        held.remove(0);
        assert!(places.take(1).is_some() && places.take(3).is_some());
        drop(held);
        assert!(places.taken.lock().expect("the places").is_empty());
    }
}

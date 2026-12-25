/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.235793
+ Revised: 	2026/12/25 19:45:12.863253
*/

//! Room that uploads share, on the disk and among the imports under way.

use std::sync::{Arc, Mutex, PoisonError};

/// So many bytes for everyone together.
#[derive(Debug)]
pub struct Room {
    most: u64,
    used: Mutex<u64>,
}

/// Part of the room, given back when it is dropped.
#[derive(Debug)]
pub struct Held {
    room: Arc<Room>,
    bytes: u64,
}

impl Room {
    /// Room for so many bytes.
    #[must_use]
    pub fn of(most: u64) -> Arc<Self> {
        Arc::new(Self {
            most,
            used: Mutex::new(0),
        })
    }

    /// Takes a part. None when there isn't that much left.
    pub fn take(self: &Arc<Self>, bytes: u64) -> Option<Held> {
        let mut held = Held {
            room: Arc::clone(self),
            bytes: 0,
        };
        held.grow(bytes).then_some(held)
    }

    fn change(&self, change: impl FnOnce(u64) -> u64) {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        *used = change(*used);
    }
}

impl Held {
    /// Takes more. False when there isn't that much left; what is held stays.
    pub fn grow(&mut self, bytes: u64) -> bool {
        let mut fits = false;
        let most = self.room.most;
        self.room.change(|used| {
            let wanted = used.saturating_add(bytes);
            fits = wanted <= most;
            if fits { wanted } else { used }
        });
        if fits {
            self.bytes += bytes;
        }
        fits
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.room.change(|used| used.saturating_sub(self.bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::Room;

    #[test]
    fn room_is_given_back_when_it_is_let_go() {
        let room = Room::of(10);
        let mut first = room.take(6).expect("there is room");
        assert!(room.take(5).is_none(), "only 4 are left");
        assert!(!first.grow(5), "nor can the first one grow past it");
        assert!(first.grow(4));
        assert!(room.take(1).is_none());
        drop(first);
        assert!(room.take(10).is_some());
        assert!(room.take(u64::MAX).is_none());
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.686028
+ Revised: 	2026/12/27 18:12:53.341681
*/

//! How many connections are open: in all, and from one address.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use renar_model_guard::is_trusted_proxy;

/// The most from one address: a few hundred phones may share that of a school or an operator.
const FROM_ONE: usize = 200;
/// The part of an IPv6 address that names a home or a phone; the rest is theirs to choose.
const NETWORK_BITS: u32 = 64;

/// Whose place it is. An IPv4 address written as an IPv6 one counts as itself. None for a proxy,
/// behind which many people share one.
fn owner(address: IpAddr) -> Option<IpAddr> {
    let address = address.to_canonical();
    if is_trusted_proxy(&address.to_string()) {
        return None;
    }
    Some(match address {
        IpAddr::V6(address) => {
            let network = Ipv6Addr::from_bits(!0 << (Ipv6Addr::BITS - NETWORK_BITS));
            IpAddr::V6(address & network)
        }
        v4 @ IpAddr::V4(_) => v4,
    })
}

#[derive(Default)]
struct Taken {
    in_all: u32,
    by_owner: HashMap<IpAddr, usize>,
}

/// The places of a port.
#[derive(Clone)]
pub struct Places {
    /// The most taken at once. An open app takes one or two, for its events and what it asks.
    most: u32,
    taken: Arc<Mutex<Taken>>,
}

/// A connection's place, free again once this is dropped.
pub struct Place {
    places: Places,
    owner: Option<IpAddr>,
}

impl Places {
    /// So many places, all free.
    pub fn new(most: u32) -> Self {
        Self {
            most,
            taken: Arc::default(),
        }
    }

    fn taken(&self) -> MutexGuard<'_, Taken> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for a connection from this address; none when there are too many.
    pub fn take(&self, address: IpAddr) -> Option<Place> {
        let owner = owner(address);
        let mut taken = self.taken();
        let from_one = owner.and_then(|owner| taken.by_owner.get(&owner).copied());
        if taken.in_all >= self.most || from_one.is_some_and(|count| count >= FROM_ONE) {
            return None;
        }
        taken.in_all += 1;
        if let Some(owner) = owner {
            *taken.by_owner.entry(owner).or_default() += 1;
        }
        drop(taken);
        Some(Place {
            places: self.clone(),
            owner,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut taken = self.places.taken();
        taken.in_all -= 1;
        let Some(owner) = self.owner else {
            return;
        };
        if let Some(count) = taken.by_owner.get_mut(&owner) {
            *count -= 1;
            if *count == 0 {
                taken.by_owner.remove(&owner);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FROM_ONE, Places};

    const IN_ALL: u32 = 2000;

    /// How many places these addresses get, of `count` they ask for in turn.
    fn got(addresses: &[&str], count: usize) -> usize {
        let places = Places::new(IN_ALL);
        let asked = addresses.iter().cycle().take(count);
        let taken = asked.map(|address| places.take(address.parse().expect("an address")));
        let taken: Vec<_> = taken.collect();
        taken.iter().flatten().count()
    }

    #[test]
    fn an_address_has_so_many_and_a_proxy_as_many_as_there_are() {
        assert_eq!(got(&["203.0.113.7"], FROM_ONE + 5), FROM_ONE);
        assert_eq!(got(&["203.0.113.7", "::ffff:203.0.113.7"], 300), FROM_ONE);
        assert_eq!(got(&["2001:db8::1", "2001:db8::2:1"], 300), FROM_ONE);
        assert_eq!(got(&["2001:db8::1", "2001:db8:0:1::1"], 300), 300);
        for proxy in ["127.0.0.1", "2606:4700::1"] {
            assert_eq!(got(&[proxy], 2005), 2000, "{proxy}");
        }
    }

    #[test]
    fn a_place_is_free_again_after_its_connection() {
        let places = Places::new(IN_ALL);
        let address = "203.0.113.7".parse().expect("an address");
        let take = || places.take(address);
        let mut taken: Vec<_> = (0..FROM_ONE).map(|_| take().expect("a place")).collect();
        assert!(take().is_none());
        drop(taken.pop());
        taken.push(take().expect("a place"));
        drop(taken);
        let left = places.taken();
        assert!(left.in_all == 0 && left.by_owner.is_empty());
    }
}

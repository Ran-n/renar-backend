/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.527140
+ Revised: 	2026/12/28 04:43:54.025386
*/

//! Whom an address stands for. Everything that counts, bans or limits by address goes by this.

use std::net::{IpAddr, Ipv6Addr};

/// The part of an IPv6 address that names a home or a phone; the rest is theirs to choose, so one of
/// them has more addresses than any count could hold.
const NETWORK_BITS: u32 = 64;

/// The address its holder is counted under: an IPv6 one stands for its first 64 bits, and an IPv4 one
/// written as an IPv6 one for itself. It is its own network.
#[must_use]
pub fn network(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let kept = Ipv6Addr::from_bits(!0 << (Ipv6Addr::BITS - NETWORK_BITS));
            IpAddr::V6(address & kept)
        }
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// The same of a written address, whatever interface it names (`fe80::1%eth0`). A text that is no
/// address stands for itself.
#[must_use]
pub fn network_of(address: &str) -> String {
    let plain = address.split_once('%').map_or(address, |(plain, _)| plain);
    plain
        .parse()
        .map_or_else(|_| address.to_owned(), |ip| network(ip).to_string())
}

/// A written address in the one form it is stored and compared in: an IPv4 one written as an IPv6 one
/// is itself. A text that is no address stays as it is.
#[must_use]
pub fn canonical(address: &str) -> String {
    let read = address.parse::<IpAddr>();
    read.map_or_else(|_| address.to_owned(), |ip| ip.to_canonical().to_string())
}

/// Python's `str.strip` also takes the four separators below the space.
fn is_space(letter: char) -> bool {
    letter.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&letter)
}

/// What somebody typed, in the same form; `None` when it is no address, as Python's `ipaddress`
/// decides.
#[must_use]
pub fn typed_address(given: &str) -> Option<String> {
    let text = given.trim_matches(is_space);
    let Some((address, zone)) = text.split_once('%') else {
        let read = text.parse::<IpAddr>().ok();
        return read.map(|address| address.to_canonical().to_string());
    };
    let is_zone = !zone.is_empty() && !zone.contains('%');
    let address = address.parse::<Ipv6Addr>().ok().filter(|_| is_zone)?;
    Some(format!("{address}%{zone}"))
}

#[cfg(test)]
mod tests {
    use super::{canonical, network_of};

    #[test]
    fn an_ipv4_address_has_one_form() {
        for (address, form) in [
            ("203.0.113.7", "203.0.113.7"),
            ("::ffff:203.0.113.7", "203.0.113.7"),
            ("::ffff:cb00:7107", "203.0.113.7"),
            ("2001:DB8:0::7", "2001:db8::7"),
            ("fe80::1%eth0", "fe80::1%eth0"),
            ("unknown", "unknown"),
        ] {
            assert_eq!(canonical(address), form, "{address}");
        }
    }

    #[test]
    fn an_ipv6_address_stands_for_its_network_and_an_ipv4_one_for_itself() {
        for (address, network) in [
            ("203.0.113.7", "203.0.113.7"),
            ("::ffff:203.0.113.7", "203.0.113.7"),
            ("2001:db8:1:2:3:4:5:6", "2001:db8:1:2::"),
            ("2001:DB8:1:2::", "2001:db8:1:2::"),
            ("fe80::1%eth0", "fe80::"),
            ("::1", "::"),
            ("unknown", "unknown"),
            ("", ""),
        ] {
            assert_eq!(network_of(address), network, "{address}");
            assert_eq!(network_of(network), network, "{network}");
        }
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.542020
+ Revised: 	2026/12/25 14:35:53.542020
*/

//! The proxies whose word about a request is taken.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Cloudflare's proxies, from <https://www.cloudflare.com/ips-v4> as the Python server has them
/// (`proxy_networks.py`): the network and how many of its bits count.
const CLOUDFLARE_V4: [(Ipv4Addr, u32); 15] = [
    (Ipv4Addr::new(173, 245, 48, 0), 20),
    (Ipv4Addr::new(103, 21, 244, 0), 22),
    (Ipv4Addr::new(103, 22, 200, 0), 22),
    (Ipv4Addr::new(103, 31, 4, 0), 22),
    (Ipv4Addr::new(141, 101, 64, 0), 18),
    (Ipv4Addr::new(108, 162, 192, 0), 18),
    (Ipv4Addr::new(190, 93, 240, 0), 20),
    (Ipv4Addr::new(188, 114, 96, 0), 20),
    (Ipv4Addr::new(197, 234, 240, 0), 22),
    (Ipv4Addr::new(198, 41, 128, 0), 17),
    (Ipv4Addr::new(162, 158, 0, 0), 15),
    (Ipv4Addr::new(104, 16, 0, 0), 13),
    (Ipv4Addr::new(104, 24, 0, 0), 14),
    (Ipv4Addr::new(172, 64, 0, 0), 13),
    (Ipv4Addr::new(131, 0, 72, 0), 22),
];
/// The same for IPv6: every range is 32 bits but one of 29.
const CLOUDFLARE_V6: [(Ipv6Addr, u32); 7] = [
    (Ipv6Addr::new(0x2400, 0xcb00, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2606, 0x4700, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2803, 0xf800, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2405, 0xb500, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2405, 0x8100, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2a06, 0x98c0, 0, 0, 0, 0, 0, 0), 29),
    (Ipv6Addr::new(0x2c0f, 0xf248, 0, 0, 0, 0, 0, 0), 32),
];

/// Whether `peer` is a proxy whose word about the client's address counts: Cloudflare, or a
/// proxy on this machine. An IPv4 address written as an IPv6 one counts as itself.
#[must_use]
pub fn is_trusted_proxy(peer: &str) -> bool {
    match peer.parse::<IpAddr>().map(|address| address.to_canonical()) {
        Ok(IpAddr::V4(address)) => {
            let within = |(net, bits): &(Ipv4Addr, u32)| {
                (address.to_bits() ^ net.to_bits()).leading_zeros() >= *bits
            };
            address.is_loopback() || CLOUDFLARE_V4.iter().any(within)
        }
        Ok(IpAddr::V6(address)) => {
            let within = |(net, bits): &(Ipv6Addr, u32)| {
                (address.to_bits() ^ net.to_bits()).leading_zeros() >= *bits
            };
            address.is_loopback() || CLOUDFLARE_V6.iter().any(within)
        }
        Err(_) => false,
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:46:40.176092
+ Revised: 	2026/12/26 01:46:40.176092
*/

//! Whose program answers at an address, from Linux's tables of connections (`/proc/net/tcp` and
//! `tcp6`). While the server is away, any account of the computer can take its port.

use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};

/// The state of a socket that waits for connections.
const LISTENING: &str = "0A";

/// An IP address as the tables have it: each four bytes as one number of the processor's.
fn written(address: IpAddr) -> String {
    let bytes = match address {
        IpAddr::V4(address) => address.octets().to_vec(),
        IpAddr::V6(address) => address.octets().to_vec(),
    };
    let (fours, _) = bytes.as_chunks::<4>();
    fours.iter().fold(String::new(), |mut text, four| {
        // Writing to a text can't fail.
        let _written = write!(text, "{:08X}", u32::from_ne_bytes(*four));
        text
    })
}

/// The accounts whose programs a connection to this address can reach.
pub fn owners(tables: &str, at: SocketAddr) -> Vec<u32> {
    let mut reaching = vec![written(at.ip()), "0".repeat(8), "0".repeat(32)];
    if let IpAddr::V4(address) = at.ip() {
        reaching.push(written(address.to_ipv6_mapped().into()));
    }
    let port = format!("{:04X}", at.port());
    let owner = |line: &str| {
        // "0: 0100007F:1F40 00000000:0000 0A 00000000:00000000 00:00000000 00000000 998 ..."
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (host, its_port) = fields.get(1)?.split_once(':')?;
        let is_one = fields.get(3) == Some(&LISTENING)
            && its_port == port
            && reaching.iter().any(|address| address == host);
        fields.get(7).filter(|_| is_one)?.parse().ok()
    };
    tables.lines().filter_map(owner).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: &str = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F40 00000000:0000 0A 00000000:00000000 00:00000000 00000000   998        0 1 1
   1: 0100007F:1F40 0100007F:C350 01 00000000:00000000 00:00000000 00000000     5        0 2 1
   2: 00000000:1F41 00000000:0000 0A 00000000:00000000 00:00000000 00000000   997        0 3 1
   3: 0200007F:1F42 00000000:0000 0A 00000000:00000000 00:00000000 00000000   996        0 4 1
  sl  local_address                         remote_address                        st tx_queue
   0: 00000000000000000000000000000000:1F43 00000000000000000000000000000000:0000 0A 0:0 0:0 0 995 0
   1: 0000000000000000FFFF00000100007F:1F44 00000000000000000000000000000000:0000 0A 0:0 0:0 0 994 0
   2: 00000000000000000000000001000000:1F45 00000000000000000000000000000000:0000 0A 0:0 0:0 0 993 0
";

    /// The tables are those of a processor that begins numbers with the smallest byte.
    #[cfg(target_endian = "little")]
    #[test]
    fn whoever_listens_where_the_updater_asks_is_found() {
        let at = |address: &str| owners(TABLES, address.parse().expect("an address"));
        assert_eq!(at("127.0.0.1:8000"), [998], "a connection isn't a listener");
        assert_eq!(at("127.0.0.1:8001"), [997], "on every interface");
        assert!(at("127.0.0.1:8002").is_empty(), "elsewhere");
        assert_eq!(
            at("127.0.0.1:8003"),
            [995],
            "on every interface, IPv6's too"
        );
        assert_eq!(at("127.0.0.1:8004"), [994]);
        assert_eq!(at("[::1]:8005"), [993]);
        assert!(at("127.0.0.1:9000").is_empty());
    }
}

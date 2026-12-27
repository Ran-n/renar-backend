/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.272719
+ Revised: 	2026/12/27 23:59:22.077840
*/

//! Which address a request comes from, behind proxies or not.

use std::net::IpAddr;

use crate::network::canonical;

/// Anything longer isn't an address and is never read as one.
const MAX_ADDRESS_CHARS: usize = 64;
const LOOPBACK: &str = "127.0.0.1";

/// Whether the text is an IP address.
#[must_use]
pub fn is_address(text: &str) -> bool {
    text.parse::<IpAddr>().is_ok()
}

/// The client a trusted proxy put last in `X-Forwarded-For`, in the form bans are stored in;
/// `None` when that isn't an address.
#[must_use]
pub fn forwarded_client(forwarded: &str) -> Option<String> {
    let last = forwarded.rsplit(',').next()?.trim();
    if last.len() > MAX_ADDRESS_CHARS {
        return None;
    }
    is_address(last).then(|| canonical(last))
}

/// What uvicorn, the Python server's web server, makes of a request before any of Renar's own code
/// runs: it takes the word of a proxy on this machine, whatever the settings say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// Who asks.
    pub client: String,
    /// `http` or `https`.
    pub scheme: String,
}

impl Origin {
    /// The origin of a request from `peer`, with its `X-Forwarded-For` (every header of that name,
    /// joined by commas) and `X-Forwarded-Proto`, both empty when missing.
    #[must_use]
    pub fn new(peer: &str, forwarded: &str, proto: &str) -> Self {
        let mut origin = Self {
            client: peer.to_owned(),
            scheme: "http".to_owned(),
        };
        if peer != LOOPBACK {
            return origin;
        }
        if matches!(proto.trim(), "http" | "https" | "ws" | "wss") {
            proto.trim().clone_into(&mut origin.scheme);
        }
        let hosts = || forwarded.split(',').map(|host| without_port(host.trim()));
        let client = hosts()
            .rev()
            .find(|host| *host != LOOPBACK)
            .or_else(|| hosts().next());
        if let Some(client) = client.filter(|client| !client.is_empty()) {
            client.clone_into(&mut origin.client);
        }
        origin
    }
}

/// `198.51.100.7:4711` and `[2001:db8::7]:4711` without the port; anything else as it is.
fn without_port(host: &str) -> &str {
    let is_port = |port: &str| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit());
    if let Some((address, rest)) = host.strip_prefix('[').and_then(|host| host.split_once(']')) {
        return if rest.is_empty() || rest.starts_with(':') {
            address
        } else {
            host
        };
    }
    match host.split_once(':') {
        Some((address, port)) if is_port(port) => address,
        _ => host,
    }
}

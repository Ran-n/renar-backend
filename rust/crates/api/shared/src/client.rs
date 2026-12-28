/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.079753
+ Revised: 	2026/12/28 06:25:26.675730
*/

//! Where a request comes from, behind a proxy or not.

use std::sync::PoisonError;

use renar_model_guard::{forwarded_client, is_address, is_trusted_proxy};

use crate::{App, Asked};

/// The most addresses remembered as warned about.
const STRANGERS: usize = 256;

/// What a request with `X-Forwarded-For` tells about its caller, where proxies are believed.
#[derive(Debug, PartialEq, Eq)]
enum Told {
    /// The address of the connection is the caller's already: a proxy on this machine named it, and
    /// [`renar_model_guard::Origin`] took its word.
    Before,
    /// Whoever sent it is no known proxy.
    ByStranger,
    /// A known proxy names the caller; `None` when that isn't an address.
    ByProxy(Option<String>),
}

impl Told {
    fn new(asked: &Asked, forwarded: &str) -> Self {
        if is_trusted_proxy(&asked.peer) {
            Self::ByProxy(forwarded_client(forwarded))
        } else if asked.port == 0 {
            Self::Before
        } else {
            Self::ByStranger
        }
    }
}

impl App {
    /// The caller's address. A proxy's word counts only when an admin said so and it is a proxy
    /// known to be honest: anyone else can write anything there.
    #[must_use]
    pub fn client_ip(&self, asked: &Asked) -> String {
        let peer = asked.peer.clone();
        let forwarded = asked
            .header("x-forwarded-for")
            .filter(|forwarded| !forwarded.is_empty());
        let Some(forwarded) = forwarded.filter(|_| self.site().trust_proxy_headers) else {
            return peer;
        };
        match Told::new(asked, &forwarded) {
            Told::ByProxy(Some(client)) => return client,
            Told::ByProxy(None) => tracing::warn!(
                "X-Forwarded-For from {peer} isn't an address; using the proxy's own"
            ),
            Told::ByStranger => self.note_stranger(&peer),
            Told::Before => {}
        }
        peer
    }

    /// Warns once of a peer that isn't a known proxy and speaks like one.
    fn note_stranger(&self, peer: &str) {
        let mut strangers = self
            .strangers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if is_address(peer) && strangers.len() < STRANGERS && strangers.insert(peer.to_owned()) {
            tracing::warn!(
                "X-Forwarded-For from {peer} ignored: it is not a trusted proxy. If it is \
                 Cloudflare's, renar-model-guard needs the ranges of cloudflare.com/ips-v4 and \
                 ips-v6 again"
            );
        }
    }

    /// `https` or `http`, as the caller's browser sees it, under the same rule.
    #[must_use]
    pub fn request_scheme(&self, asked: &Asked) -> String {
        let forwarded = asked.header("x-forwarded-proto").unwrap_or_default();
        let last = forwarded
            .rsplit(',')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let named = matches!(last.as_str(), "http" | "https");
        if named && self.site().trust_proxy_headers && is_trusted_proxy(&asked.peer) {
            return last;
        }
        asked.scheme.clone()
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, Method, Uri};

    use super::{Asked, Told};

    fn told(socket: &str, forwarded: &'static str) -> (String, Told) {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static(forwarded));
        let request = (Method::GET, &Uri::from_static("/"), headers);
        let asked = Asked::new(request, socket.parse().expect("an address"));
        let told = Told::new(&asked, forwarded);
        (asked.peer, told)
    }

    /// Behind a proxy on this machine every visitor would be warned about otherwise.
    #[test]
    fn whom_a_proxy_on_this_machine_named_is_no_stranger() {
        let (caller, before) = told("127.0.0.1:4711", "203.0.113.1");
        assert_eq!((caller.as_str(), before), ("203.0.113.1", Told::Before));
        let (caller, stranger) = told("203.0.113.9:4711", "203.0.113.1");
        let expected = ("203.0.113.9", Told::ByStranger);
        assert_eq!((caller.as_str(), stranger), expected);
    }

    #[test]
    fn a_known_proxy_names_the_caller() {
        let named = |forwarded| told("[2606:4700::1]:4711", forwarded).1;
        let caller = Told::ByProxy(Some("203.0.113.1".to_owned()));
        assert_eq!(named("198.51.100.2, 203.0.113.1"), caller);
        assert_eq!(named("nobody"), Told::ByProxy(None));
    }
}

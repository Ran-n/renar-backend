/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.079753
+ Revised: 	2026/12/25 18:17:06.241019
*/

//! Where a request comes from, behind a proxy or not.

use std::sync::PoisonError;

use renar_model_guard::{forwarded_client, is_address, is_trusted_proxy};

use crate::{App, Asked};

/// The most addresses remembered as warned about.
const STRANGERS: usize = 256;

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
        if !is_trusted_proxy(&peer) {
            self.note_stranger(&peer);
            return peer;
        }
        forwarded_client(&forwarded).unwrap_or_else(|| {
            tracing::warn!("X-Forwarded-For from {peer} isn't an address; using the proxy's own");
            peer
        })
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

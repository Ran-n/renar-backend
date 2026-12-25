/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:59.510572
+ Revised: 	2026/12/25 16:38:31.853043
*/

//! The caller's own clock. The app sends how far it is from UTC, so a watch counts on the day it
//! was for whoever watched.

use crate::Asked;

/// In minutes: fourteen hours either way.
const FURTHEST: i32 = 840;

impl Asked {
    /// The minutes the caller's clock is ahead of UTC. None when they don't say, or say something
    /// that can't be: a watch is never refused for it.
    #[must_use]
    pub fn utc_offset(&self) -> Option<i32> {
        let given = self.header("x-utc-offset")?;
        let minutes = given.trim().parse().ok();
        let minutes = minutes.filter(|minutes: &i32| (-FURTHEST..=FURTHEST).contains(minutes));
        if minutes.is_none() {
            tracing::debug!("an X-UTC-Offset that can't be is passed over");
        }
        minutes
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::http::{HeaderMap, HeaderValue, Method, Uri};

    use super::*;

    #[test]
    fn a_clock_that_cant_be_is_unknown() {
        let read = |given: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-utc-offset", HeaderValue::from_static(given));
            let socket = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
            Asked::new((Method::GET, &Uri::from_static("/"), headers), socket).utc_offset()
        };
        let read = ["120", " -840 ", "841", "two", ""].map(read);
        assert_eq!(read, [Some(120), Some(-840), None, None, None]);
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.146662
+ Revised: 	2026/12/25 16:38:32.487025
*/

//! Statistics, badges, premium's options, app versions and what the service routes keep. Nothing is ported yet: "Statistics" in docs/rust-server.md says what goes here.

use renar_api_shared::{Route, WatchListener};

/// What is called when someone's watches changed, in this order.
pub const WATCHERS: &[WatchListener] = &[];

/// The routes of this area.
#[must_use]
pub fn routes() -> Vec<Route> {
    Vec::new()
}

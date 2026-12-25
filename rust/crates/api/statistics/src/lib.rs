/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.146662
+ Revised: 	2026/12/25 17:24:58.558148
*/

//! Statistics, badges, premium's options, app versions and what the service routes keep.

mod counts;
mod premium;
mod stats;
mod streak;

use axum::http::Method;
use renar_api_shared::{Route, WatchListener};

/// What is called when someone's watches changed, in this order.
pub const WATCHERS: &[WatchListener] = &[];

/// The routes of this area, in the order of the Python server's routers.
#[must_use]
pub fn routes() -> Vec<Route> {
    stats_routes()
}

fn stats_routes() -> Vec<Route> {
    let metrics = "/stats/ranking/metrics";
    vec![
        Route::new(Method::GET, "/stats", stats::stats),
        Route::new(Method::GET, metrics, stats::ranking_metrics),
        Route::new(Method::GET, "/stats/ranking", stats::ranking),
    ]
}

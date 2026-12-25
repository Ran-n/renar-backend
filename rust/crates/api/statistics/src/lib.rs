/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.146662
+ Revised: 	2026/12/25 17:24:58.558148
*/

//! Statistics, badges, premium's options, app versions and what the service routes keep.

pub mod badges;
mod counts;
mod premium;
mod stats;
mod streak;

use axum::http::Method;
use renar_api_shared::{Route, WatchListener};

/// What is called when someone's watches changed, in this order.
pub const WATCHERS: &[WatchListener] = &[badges::after_watch];

/// The routes of this area, in the order of the Python server's routers.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = stats_routes();
    routes.extend(badge_routes());
    routes
}

fn badge_routes() -> Vec<Route> {
    let catalog = "/badges/catalog";
    let showcase = "/badges/showcase";
    let theirs = "/users/{user_id}/badges";
    vec![
        Route::new(Method::GET, catalog, badges::badge_catalog),
        Route::new(Method::GET, "/badges/mine", badges::mine),
        Route::new(Method::GET, "/badges/unseen", badges::unseen),
        Route::new(Method::POST, "/badges/seen", badges::mark_seen),
        Route::new(Method::GET, "/badges/progress", badges::progress),
        Route::new(Method::PUT, showcase, badges::set_showcase),
        Route::new(Method::GET, theirs, badges::of_user),
    ]
}

fn stats_routes() -> Vec<Route> {
    let metrics = "/stats/ranking/metrics";
    vec![
        Route::new(Method::GET, "/stats", stats::stats),
        Route::new(Method::GET, metrics, stats::ranking_metrics),
        Route::new(Method::GET, "/stats/ranking", stats::ranking),
    ]
}

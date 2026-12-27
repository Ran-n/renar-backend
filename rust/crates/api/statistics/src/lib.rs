/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:00.146662
+ Revised: 	2026/12/27 15:16:21.733738
*/

//! Statistics, badges, premium's options, app versions and what the service routes keep.

pub mod badges;
mod counts;
mod premium;
pub mod releases;
mod stats;
mod streak;
mod style;
mod svc;

pub use svc::canonical_address;

use axum::http::Method;
use renar_api_shared::{Route, WatchListener};

pub use style::restored_style;

/// What is called when someone's watches changed, in this order.
pub const WATCHERS: &[WatchListener] = &[badges::after_watch];

/// The routes of this area, in the order of the Python server's routers.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = stats_routes();
    routes.extend(badge_routes());
    routes.extend(premium_routes());
    routes.extend(release_routes());
    routes.extend(service_routes());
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
        Route::new(Method::GET, "/badges/streak/days", badges::streak_days),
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

fn premium_routes() -> Vec<Route> {
    let request = "/premium/verification-request";
    vec![
        Route::new(Method::GET, "/premium/palette", style::palette),
        Route::new(Method::PATCH, "/premium/style", style::update),
        Route::new(Method::POST, request, style::ask_verification),
        Route::new(Method::DELETE, request, style::withdraw_verification),
    ]
}

/// The routes the website's own server calls.
fn service_routes() -> Vec<Route> {
    vec![
        Route::new(Method::GET, "/svc/bans", svc::bans),
        Route::new(Method::POST, "/svc/bans", svc::ban),
        Route::new(Method::POST, "/svc/strikes", svc::strike),
    ]
}

fn release_routes() -> Vec<Route> {
    let file = "/app-releases/{release_id}/download";
    vec![
        Route::new(Method::GET, "/app-releases/latest", releases::latest),
        Route::new(Method::GET, file, releases::download),
    ]
}

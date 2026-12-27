/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.341021
+ Revised: 	2026/12/27 05:44:20.218019
*/

//! The catalogue: searching films, series and books, their pages, and their pictures.
//!
//! An answer names everything by this server's own numbers: a title, a person, an edition. What a
//! catalogue calls them never leaves the server.

mod adaptations;
mod answers;
mod artwork;
mod asking;
mod credits;
mod details;
mod editions;
mod entry;
mod images;
mod lists;
mod lists_ahead;
mod public;
mod read;
mod seasons;
mod streaming;

use axum::http::Method;
pub use lists_ahead::keep_book_lists;
use renar_api_shared::Route;

/// The routes under `/catalog`, and those of the catalogues' pictures.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = vec![
        Route::new(Method::GET, "/catalog/search", lists::search),
        Route::new(Method::GET, "/catalog/trending", lists::trending),
        Route::new(Method::GET, "/catalog/popular", lists::popular),
        Route::new(Method::GET, "/catalog/{title_id}", details::details),
        Route::new(Method::GET, "/catalog/{title_id}/credits", credits::credits),
        Route::new(
            Method::GET,
            "/catalog/{title_id}/seasons/{season}",
            seasons::season,
        ),
        Route::new(Method::GET, "/catalog/{title_id}/artwork", artwork::artwork),
        Route::new(
            Method::GET,
            "/catalog/{title_id}/seasons/{season}/episodes/{episode}/stills",
            artwork::stills,
        ),
        Route::new(
            Method::GET,
            "/catalog/{title_id}/adaptations",
            adaptations::adaptations,
        ),
        Route::new(
            Method::GET,
            "/catalog/{title_id}/editions",
            editions::editions,
        ),
        Route::new(Method::GET, "/catalog/isbn/{isbn}", editions::isbn),
    ];
    routes.push(Route::new(Method::GET, "/t/{title_id}", public::title_page));
    routes.extend(images::routes());
    routes
}

/// The route of the services people watch at.
#[must_use]
pub fn streaming() -> Vec<Route> {
    vec![Route::new(
        Method::GET,
        "/streaming/providers",
        streaming::providers,
    )]
}

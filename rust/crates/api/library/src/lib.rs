/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:58.257919
+ Revised: 	2026/12/25 16:38:31.347339
*/

//! Someone's own library: the films, series and books they mean to watch or read, are at, or have
//! finished.

mod adding;
mod fitting;
mod owned;

use axum::http::Method;
use renar_api_shared::Route;

/// The routes under `/media`.
#[must_use]
pub fn routes() -> Vec<Route> {
    vec![
        Route::new(Method::POST, "/media", adding::add),
        Route::new(Method::GET, "/media/{item_id}", owned::show),
    ]
}

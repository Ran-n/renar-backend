/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:58.257919
+ Revised: 	2026/12/27 21:29:37.682164
*/

//! Someone's own library: the films, series and books they mean to watch or read, are at, or have
//! finished.

mod adding;
mod changing;
mod dates;
mod diary;
mod edition;
mod episodes;
mod finishing;
mod fitting;
mod held;
mod listing;
mod lists;
mod owned;
mod pictures;
mod places;
mod ratings;
mod requests;
mod rewatches;
mod seasons;
mod summary;
mod translations;
mod upcoming;

use axum::http::Method;
use renar_api_shared::{App, PICTURES, Route};

pub use finishing::keep_late_seasons;

/// The routes under `/media`, `/lists`, `/upcoming` and `/diary`, in the order the Python
/// server has them.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = Vec::from(media());
    routes.extend(stills());
    routes.extend(watches());
    routes.extend(corrections());
    routes.extend(marks());
    routes.extend(others());
    routes
}

/// The library and its entries.
fn media() -> [Route; 16] {
    [
        Route::new(Method::GET, "/media", listing::list),
        Route::new(Method::POST, "/media", adding::add),
        Route::new(Method::GET, "/media/keys", listing::keys),
        Route::new(Method::GET, "/media/by-title/{title_id}", listing::by_title),
        Route::new(Method::GET, "/media/ratings", ratings::of_title),
        Route::new(Method::POST, "/media/ratings/batch", ratings::of_titles),
        Route::new(Method::GET, "/media/episode-ratings", ratings::of_episode),
        Route::new(
            Method::GET,
            "/media/episode-ratings/show",
            ratings::of_series,
        ),
        Route::new(
            Method::GET,
            "/media/{item_id}/status-history",
            listing::history,
        ),
        Route::new(Method::GET, "/media/{item_id}", owned::show),
        Route::new(Method::PATCH, "/media/{item_id}", changing::change),
        Route::new(Method::DELETE, "/media/{item_id}", changing::remove),
        Route::new(Method::PUT, "/media/{item_id}/poster", pictures::set_poster)
            .long_bodies(PICTURES, App::has_token),
        Route::new(
            Method::DELETE,
            "/media/{item_id}/poster",
            pictures::clear_poster,
        ),
        Route::new(
            Method::PUT,
            "/media/{item_id}/backdrop",
            pictures::set_backdrop,
        )
        .long_bodies(PICTURES, App::has_token),
        Route::new(
            Method::DELETE,
            "/media/{item_id}/backdrop",
            pictures::clear_backdrop,
        ),
    ]
}

/// The pictures someone put in place of episodes'.
fn stills() -> [Route; 2] {
    [
        Route::new(
            Method::PUT,
            "/media/{item_id}/episodes/{season}/{episode}/still",
            pictures::set_still,
        )
        .long_bodies(PICTURES, App::has_token),
        Route::new(
            Method::DELETE,
            "/media/{item_id}/episodes/{season}/{episode}/still",
            pictures::clear_still,
        ),
    ]
}

/// What was watched of an entry.
fn watches() -> [Route; 5] {
    [
        Route::new(Method::GET, "/media/{item_id}/episodes", episodes::list),
        Route::new(Method::POST, "/media/{item_id}/rewatch", rewatches::add),
        Route::new(Method::DELETE, "/media/{item_id}/rewatch", rewatches::undo),
        Route::new(
            Method::GET,
            "/media/{item_id}/rewatch-events",
            rewatches::list,
        ),
        Route::new(
            Method::DELETE,
            "/media/{item_id}/rewatch-events/{event_id}",
            rewatches::remove,
        ),
    ]
}

/// Dates, places and the grade of a rewatch.
fn corrections() -> [Route; 5] {
    [
        Route::new(Method::PATCH, "/media/{item_id}/watch-date", dates::first),
        Route::new(
            Method::PATCH,
            "/media/{item_id}/rewatch-events/{event_id}/date",
            dates::of_event,
        ),
        Route::new(
            Method::PUT,
            "/media/{item_id}/watch-place",
            places::of_watch,
        ),
        Route::new(
            Method::PUT,
            "/media/{item_id}/rewatch-events/{event_id}/place",
            places::of_event,
        ),
        Route::new(
            Method::PATCH,
            "/media/{item_id}/rewatch-events/{event_id}",
            rewatches::rate,
        ),
    ]
}

/// Episodes marked as watched, and the grades of seasons.
fn marks() -> [Route; 4] {
    [
        Route::new(
            Method::PUT,
            "/media/{item_id}/episodes/{season}/{episode}",
            episodes::set,
        ),
        Route::new(
            Method::POST,
            "/media/{item_id}/episodes/bulk",
            episodes::bulk,
        ),
        Route::new(
            Method::PUT,
            "/media/{item_id}/seasons/{season}/rating",
            seasons::set_rating,
        ),
        Route::new(
            Method::DELETE,
            "/media/{item_id}/seasons/{season}/rating",
            seasons::clear_rating,
        ),
    ]
}

/// Lists, what is to come and the diary.
fn others() -> [Route; 11] {
    [
        Route::new(Method::GET, "/lists", lists::all),
        Route::new(Method::POST, "/lists", lists::create),
        Route::new(Method::GET, "/lists/{list_id}", lists::show),
        Route::new(Method::PATCH, "/lists/{list_id}", lists::rename),
        Route::new(Method::DELETE, "/lists/{list_id}", lists::delete),
        Route::new(Method::POST, "/lists/{list_id}/items", lists::add_item),
        Route::new(
            Method::DELETE,
            "/lists/{list_id}/items/{item_id}",
            lists::remove_item,
        ),
        Route::new(
            Method::PUT,
            "/lists/{list_id}/items/reorder",
            lists::reorder,
        ),
        Route::new(Method::GET, "/upcoming", upcoming::list),
        Route::new(Method::GET, "/upcoming/history", upcoming::history),
        Route::new(Method::GET, "/diary", diary::list),
    ]
}

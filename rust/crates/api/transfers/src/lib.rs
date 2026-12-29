/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.340653
+ Revised: 	2026/12/29 15:33:55.126553
*/

//! Importing and exporting someone's data.
//!
//! An import takes a stranger's file: it is written to the disk as it comes in, looked into on a
//! thread that has a minute for it, and imported after the answer. An export is made by one worker
//! after the other and waits on the disk for its owner. What comes from another service counts for the
//! badges that need no tap here; a file of Renar's own gives none.

mod archives;
mod exporting;
mod importing;
mod jobs;
mod limits;
mod lists;
mod progress;
mod refusal;
mod renar;
mod room;
mod rows;
mod scratch;
mod silence;
mod tally;
mod threads;
mod tv_time;
mod values;

use axum::http::Method;
use renar_api_shared::{App, FILES, Route};

pub use exporting::{delete_export, drop_lost_exports, purge_expired_exports};

/// The routes of this area.
#[must_use]
pub fn routes() -> Vec<Route> {
    vec![
        Route::new(Method::GET, "/import/sources", importing::sources),
        Route::new(Method::POST, "/import", importing::import).long_bodies(FILES, App::has_token),
        Route::new(Method::GET, "/import/status", importing::status),
        Route::new(Method::POST, "/export/data", exporting::ask),
        Route::new(Method::GET, "/export/data/status", exporting::status),
        Route::new(Method::GET, "/export/data/download", exporting::download),
    ]
}

/// Deletes what the imports of a server that was killed left on the disk. Call it before the
/// server answers anyone.
pub fn sweep(app: &App) {
    scratch::sweep(&app.settings.media_dir);
}

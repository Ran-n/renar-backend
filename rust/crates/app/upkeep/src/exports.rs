/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.473925
+ Revised: 	2026/12/25 20:16:44.381430
*/

//! Deleting the exports that nobody fetched in time.

use renar_api_shared::App;
use renar_api_transfers::purge_expired_exports;

use crate::lasting::to_its_end;
use crate::run::{Done, Failed};

/// Deletes every export whose time is over.
pub async fn drop_expired(app: App) -> Done {
    let purge = {
        let app = app.clone();
        async move { purge_expired_exports(&app).await }
    };
    let purged = to_its_end(&app, purge).await;
    let purged = purged.ok_or_else(|| Failed::Told("deleting exports panicked".to_owned()))?;
    Ok(format!("{} exports purged", purged?))
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.473925
+ Revised: 	2026/12/28 06:30:07.936388
*/

//! Deleting the exports that nobody fetched in time, and the files that no export has.

use renar_api_shared::App;
use renar_api_transfers::{drop_lost_exports, purge_expired_exports};

use crate::lasting::to_its_end;
use crate::run::{Done, Failed};

/// Deletes every export whose time is over, and every file without one.
pub async fn drop_expired(app: App) -> Done {
    let purge = {
        let app = app.clone();
        async move { purge_expired_exports(&app).await }
    };
    let purged = to_its_end(&app, purge).await;
    // One that can't be deleted keeps no lost file.
    let lost = drop_lost_exports(&app).await;
    let purged = purged.ok_or_else(|| Failed::Told("deleting exports panicked".to_owned()))?;
    let (purged, lost) = (purged?, lost?);
    Ok(format!(
        "{purged} exports purged, {lost} files without one deleted"
    ))
}

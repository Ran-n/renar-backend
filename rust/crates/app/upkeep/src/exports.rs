/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.473925
+ Revised: 	2026/12/25 18:37:27.473925
*/

//! Deleting the exports that nobody fetched in time.

use std::io::ErrorKind;
use std::path::PathBuf;

use renar_api_shared::{ApiError, App};

use crate::lasting::to_its_end;
use crate::run::{Done, Failed};

/// Where the export of an account is.
fn file_of(app: &App, user: i32) -> PathBuf {
    let folder = app.settings.media_dir.join("exports");
    folder.join(format!("{user}.7z"))
}

/// Deletes the export of an account, if there is one. A failure is only logged: the account or
/// its row is gone, and whoever runs the server deletes the file.
pub async fn delete_file(app: &App, user: i32) {
    let file = file_of(app, user);
    match tokio::fs::remove_file(&file).await {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            tracing::error!("{} must be deleted by hand: {error}", file.display());
        }
        _ => {}
    }
}

/// Deletes one export and its row together: while the row is held its owner can't ask for a new
/// one, whose file would have the same name.
async fn drop_one(app: App, user: i32) -> Result<bool, ApiError> {
    let mut work = app.database.begin().await?;
    let is_due = work.drop_expired_export(user).await?;
    if is_due {
        delete_file(&app, user).await;
        work.commit().await?;
    }
    Ok(is_due)
}

/// Deletes every export whose time is over.
pub async fn drop_expired(app: App) -> Done {
    let due = app.database.begin().await?.expired_exports().await?;
    let mut dropped = 0;
    for user in due {
        let done = to_its_end(&app, drop_one(app.clone(), user)).await;
        let done = done.ok_or_else(|| Failed::Told(format!("the export of {user} panicked")))?;
        dropped += usize::from(done?);
    }
    Ok(format!("{dropped} exports purged"))
}

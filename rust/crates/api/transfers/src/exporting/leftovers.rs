/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 06:30:08.881635
+ Revised: 	2026/12/28 06:30:08.881635
*/

//! Export files that no export has: of an account that was deleted when the server was stopped, or one
//! that couldn't be deleted in its time. Nothing else would ever look for them, and each holds all that
//! somebody has here.

use std::fs::{self, ReadDir};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use renar_api_shared::{ApiError, App, aside};

use super::queue::Exports;
use super::{delete_export, file_of};

/// How many files are looked at in one go.
const AT_ONCE: usize = 1000;
/// A file this new may be of an export that another program of this server's makes right now.
const NEW: Duration = Duration::from_hours(1);

/// Whose export a file is.
fn owner(path: &Path) -> Option<i32> {
    let is_archive = path.extension().is_some_and(|end| end == "7z");
    let name = path.file_stem().filter(|_| is_archive)?;
    name.to_str()?.parse().ok()
}

fn is_old(path: &Path) -> bool {
    let written = fs::metadata(path).and_then(|file| file.modified());
    written.is_ok_and(|written| written.elapsed().is_ok_and(|age| age >= NEW))
}

/// The owners of the next files, at most so many.
fn next(files: &mut ReadDir) -> Result<Vec<i32>, ApiError> {
    let mut owners = Vec::new();
    while owners.len() < AT_ONCE
        && let Some(file) = files.next()
    {
        owners.extend(owner(&file.map_err(unlisted)?.path()));
    }
    Ok(owners)
}

#[expect(clippy::needless_pass_by_value, reason = "map_err gives it")]
fn unlisted(error: std::io::Error) -> ApiError {
    ApiError::Crash(format!("the exports can't be listed: {error}"))
}

/// Deletes a file if it still has no export. Nobody can ask for one of the same account meanwhile.
async fn drop_lost(app: &App, user: i32) -> Result<bool, ApiError> {
    let exports = app.memory::<Exports>();
    let Some(_asking) = exports.ask(user) else {
        return Ok(false);
    };
    let job = app.database.begin().await?.export_job(user).await?;
    let file = file_of(app, user);
    if job.is_some() || !aside(move || is_old(&file)).await? {
        return Ok(false);
    }
    delete_export(app, user).await;
    Ok(true)
}

/// Deletes the export files that no export has, but for new ones, for the regular upkeep. Gives how
/// many.
///
/// # Errors
///
/// When the database fails or the folder can't be read.
pub async fn drop_lost_exports(app: &App) -> Result<usize, ApiError> {
    let folder = app.settings.media_dir.join("exports");
    let mut files = match aside(move || fs::read_dir(folder)).await? {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        read => read.map_err(unlisted)?,
    };
    let mut gone = 0;
    loop {
        let read = move || {
            let owners = next(&mut files);
            (files, owners)
        };
        let owners;
        (files, owners) = aside(read).await?;
        let owners = owners?;
        if owners.is_empty() {
            return Ok(gone);
        }
        let mut work = app.database.begin().await?;
        let lost = work.without_export_job(&owners).await?;
        drop(work);
        for user in lost {
            gone += usize::from(drop_lost(app, user).await?);
        }
    }
}

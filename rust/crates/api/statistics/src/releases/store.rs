/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:12:34.392579
+ Revised: 	2026/12/28 13:19:16.341452
*/

//! Publishing and removing releases. A file is named after its BLAKE3 hash under
//! `<media folder>/app-releases/`. Its SHA-256 is kept too, which is what phones check.

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, App, aside};
use renar_platform_database::statistics::Release;
use renar_platform_database::{Failure, Work};
use renar_platform_updates::put_in_place;
use tokio::fs;
use tokio::io::AsyncRead;
use tokio::sync::Mutex;

use super::parts::{Part, folder};
use super::upload::{Digests, broken, copy};
use super::{ReleaseOut, newest_first};

const MOST_BYTES: u64 = 200 * 1024 * 1024;
const OTHER_CONTENT: &str = "Version already published with different content; bump the version";
const AT_ONCE: &str = "Another upload published this version or file at the same time";

/// Held from the first look at the database until the file is in its place or gone: the same bytes
/// have the same file, which a deletion would otherwise take from whoever publishes them meanwhile.
/// Taken before a connection, never the other way round.
static CHANGING: Mutex<()> = Mutex::const_new(());

/// What an upload says about itself.
#[derive(Debug, Clone, Copy)]
pub struct UploadMeta<'a> {
    /// The phones it runs on.
    pub platform: &'a str,
    /// Its version, as numbers with dots.
    pub version: &'a str,
    /// What is new in it.
    pub notes: Option<&'a str>,
    /// The publisher's signature.
    pub signature: Option<&'a str>,
}

/// What an upload came to.
#[derive(Debug)]
pub enum Stored {
    /// A new release.
    New(ReleaseOut),
    /// The same file was published under this version before.
    Already(ReleaseOut),
}

pub fn file_of(app: &App, blake3: &str) -> PathBuf {
    folder(app).join(format!("{blake3}.apk"))
}

/// Stores an uploaded file. The same bytes again for a stored version give that release, filling
/// in a missing signature and putting back a file that was lost. Other bytes are refused: installed apps compare versions and would
/// never fetch the replacement.
///
/// # Errors
///
/// When it is no app, too large or published otherwise, or the database or the disk fails.
///
/// Whoever may be cut off does it, and [`delete`], in [`App::to_the_end`]: the file goes with the row.
pub async fn store_upload(
    app: &App,
    mut source: impl AsyncRead + Unpin,
    meta: UploadMeta<'_>,
) -> Result<Stored, ApiError> {
    let part = Part::Upload.place(app).await;
    let part = part.map_err(|error| broken("given a folder", &error))?;
    let stored = match copy(&mut source, &part, MOST_BYTES).await {
        Ok(digests) => publish(app, (&part, digests), meta).await,
        Err(refusal) => Err(refusal),
    };
    // Gone already when it became a release.
    if let Err(error) = fs::remove_file(&part).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("an upload's part {} stays: {error}", part.display());
    }
    stored
}

/// The release of this version and platform, if published.
async fn of_version(work: &mut Work, meta: UploadMeta<'_>) -> Result<Option<Release>, Failure> {
    let releases = work.releases(Some(meta.platform)).await?;
    Ok(releases
        .into_iter()
        .find(|release| release.version == meta.version))
}

/// Moves an upload, which is on the disk already, to where its release has it.
async fn take_its_place(part: &Path, path: &Path) -> Result<(), ApiError> {
    let (from, to) = (part.to_owned(), path.to_owned());
    let moved = aside(move || put_in_place(&from, &to)).await?;
    moved.map_err(|error| broken("moved in place", &error))
}

/// Whether a file is there with all its bytes, as far as its length tells.
async fn is_whole(path: &Path, size: u64) -> bool {
    let known = fs::metadata(path).await;
    known.is_ok_and(|known| known.is_file() && known.len() == size)
}

async fn same_again(
    app: &App,
    (mut work, mut existing): (Work, Release),
    (part, digests): (&Path, &Digests),
    meta: UploadMeta<'_>,
) -> Result<Stored, ApiError> {
    if existing.blake3 != digests.blake3 {
        return Err(ApiError::Refused(StatusCode::CONFLICT, OTHER_CONTENT));
    }
    let path = file_of(app, &existing.blake3);
    if !is_whole(&path, digests.size).await {
        let shown = path.display();
        tracing::warn!("{shown} was gone or cut short: the same file, uploaded again, replaces it");
        take_its_place(part, &path).await?;
    }
    if let (None, Some(signature)) = (&existing.signature, meta.signature) {
        work.sign_release(existing.id, signature).await?;
        work.commit().await?;
        existing.signature = Some(signature.to_owned());
    }
    let (platform, version) = (meta.platform, meta.version);
    tracing::info!("app release {platform} {version} re-uploaded with the same content");
    Ok(Stored::Already(existing.into()))
}

/// The release of these bytes when its twin published it since [`of_version`] looked. The same
/// bytes under another version are refused.
async fn published_since(
    work: &mut Work,
    blake3: &str,
    meta: UploadMeta<'_>,
) -> Result<Option<Release>, ApiError> {
    let Some(same) = work.release_of_file(blake3).await? else {
        return Ok(None);
    };
    if same.platform == meta.platform && same.version == meta.version {
        return Ok(Some(same));
    }
    let (platform, version) = (same.platform, same.version);
    let reason = format!("This file is already published as {platform} {version}");
    Err(ApiError::Explained(StatusCode::CONFLICT, reason))
}

fn release_of(meta: UploadMeta<'_>, digests: Digests) -> Release {
    Release {
        id: 0,
        platform: meta.platform.to_owned(),
        version: meta.version.to_owned(),
        blake3: digests.blake3,
        sha256: digests.sha256,
        size_bytes: i64::try_from(digests.size).unwrap_or(i64::MAX),
        changelog: meta.notes.map(str::to_owned),
        signature: meta.signature.map(str::to_owned),
        uploaded_at: Utc::now(),
    }
}

async fn publish(
    app: &App,
    (part, digests): (&Path, Digests),
    meta: UploadMeta<'_>,
) -> Result<Stored, ApiError> {
    let _changing = CHANGING.lock().await;
    let mut work = app.database.begin().await?;
    let existing = match of_version(&mut work, meta).await? {
        None => published_since(&mut work, &digests.blake3, meta).await?,
        found => found,
    };
    if let Some(existing) = existing {
        return same_again(app, (work, existing), (part, &digests), meta).await;
    }
    let release = release_of(meta, digests);
    take_its_place(part, &file_of(app, &release.blake3)).await?;
    insert(app, work, &release).await
}

async fn committed(mut work: Work, release: &Release) -> Result<Release, Failure> {
    let stored = work.add_release(release).await?;
    work.commit().await?;
    Ok(stored)
}

/// Writes the row of a file already in place; [`lost`] says what becomes of that after a failure.
async fn insert(app: &App, work: Work, release: &Release) -> Result<Stored, ApiError> {
    let failure = match committed(work, release).await {
        Ok(stored) => {
            let (platform, version) = (&stored.platform, &stored.version);
            let (size, hash) = (stored.size_bytes, &stored.blake3);
            tracing::info!(
                "stored app release {platform} {version} ({size} bytes, blake3 {hash:.12})"
            );
            return Ok(Stored::New(stored.into()));
        }
        Err(failure) => failure,
    };
    lost(app, release, failure).await
}

async fn release_of_file(app: &App, blake3: &str) -> Result<Option<Release>, Failure> {
    app.database.begin().await?.release_of_file(blake3).await
}

/// After a failed insert. The file is named by its content, so it goes only when the database says
/// that no release has it: another upload of the same bytes may have won, or this one was stored and
/// only the answer was lost.
async fn lost(app: &App, release: &Release, failure: Failure) -> Result<Stored, ApiError> {
    let path = file_of(app, &release.blake3);
    let is_conflict = failure.is_conflict();
    let refusal = if is_conflict {
        ApiError::Refused(StatusCode::CONFLICT, AT_ONCE)
    } else {
        failure.into()
    };
    match release_of_file(app, &release.blake3).await {
        Ok(Some(there))
            if there.platform == release.platform && there.version == release.version =>
        {
            let stored = if is_conflict {
                Stored::Already
            } else {
                Stored::New
            };
            return Ok(stored(there.into()));
        }
        Ok(Some(_)) => {}
        Ok(None) => {
            if let Err(error) = fs::remove_file(&path).await {
                let shown = path.display();
                tracing::warn!("a file without a release stays at {shown}: {error}");
            }
        }
        Err(unknown) => {
            let shown = path.display();
            tracing::error!("{shown} stays: whether a release has it can't be read: {unknown}");
        }
    }
    Err(refusal)
}

/// Every release by platform, newest version first.
///
/// # Errors
///
/// When the database fails.
pub async fn all_by_platform(app: &App) -> Result<Vec<(String, Vec<ReleaseOut>)>, ApiError> {
    let releases = app.database.begin().await?.releases(None).await?;
    let mut platforms: Vec<String> = Vec::new();
    for release in &releases {
        if !platforms.contains(&release.platform) {
            platforms.push(release.platform.clone());
        }
    }
    let mut grouped: Vec<(String, Vec<ReleaseOut>)> = platforms
        .into_iter()
        .map(|platform| (platform, Vec::new()))
        .collect();
    for release in newest_first(releases)? {
        let group = grouped
            .iter_mut()
            .find(|(name, _)| *name == release.platform);
        if let Some((_, group)) = group {
            group.push(release.into());
        }
    }
    Ok(grouped)
}

/// Removes a release and its file; false when there is none with this number.
///
/// # Errors
///
/// When the database fails.
pub async fn delete(app: &App, id: i64) -> Result<bool, ApiError> {
    let _changing = CHANGING.lock().await;
    let mut work = app.database.begin().await?;
    let Some(release) = work.delete_release(id).await? else {
        return Ok(false);
    };
    work.commit().await?;
    let path = file_of(app, &release.blake3);
    let (platform, version) = (&release.platform, &release.version);
    match fs::remove_file(&path).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let shown = path.display();
            tracing::warn!("app release {platform} {version} had no file at {shown}");
        }
        // The row is gone either way: the file is left for the operator.
        Err(error) => tracing::error!(
            "app release {platform} {version}: its file {} could not be removed: {error}",
            path.display()
        ),
    }
    tracing::info!("deleted app release {platform} {version}");
    Ok(true)
}

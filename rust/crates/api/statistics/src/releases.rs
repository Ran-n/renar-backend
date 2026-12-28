/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:12:34.291073
+ Revised: 	2026/12/28 09:32:42.651496
*/

//! The app's own updates: installed apps ask for the newest file for their phone and download it.
//! Nobody need be signed in, and everyone gets the same files. Publishing and deleting them is
//! the panel's, through [`store_upload`], [`delete`] and [`all_by_platform`]. The server
//! calls [`sweep`] when it starts.

mod download;
mod parts;
mod range;
mod store;
mod upload;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, Call, Choice, Whole, json, moment};
use renar_platform_database::statistics::Release;
use serde::Serialize;

pub(crate) use download::download;
pub use parts::{Part, sweep};
pub use store::{Stored, UploadMeta, all_by_platform, delete, store_upload};

/// One for each kind of phone the app is built for.
pub const PLATFORMS: [(&str, &str); 3] = [
    ("android-arm64-v8a", "android-arm64-v8a"),
    ("android-armeabi-v7a", "android-armeabi-v7a"),
    ("android-x86_64", "android-x86_64"),
];

/// A release as the apps and the panel read it.
#[derive(Debug, Serialize)]
pub struct ReleaseOut {
    /// Its number.
    pub id: i32,
    /// The phones it runs on.
    pub platform: String,
    /// Its version, as numbers with dots.
    pub version: String,
    /// The size of its file.
    pub size_bytes: i64,
    /// The file's SHA-256 hash.
    pub sha256: String,
    /// The file's BLAKE3 hash, which names it on the disk.
    pub blake3: String,
    /// What is new in it.
    pub notes: Option<String>,
    /// The publisher's signature.
    pub signature: Option<String>,
    /// When it was published.
    #[serde(serialize_with = "moment")]
    pub uploaded_at: DateTime<Utc>,
    /// Where the apps fetch it.
    pub download_url: String,
}

impl From<Release> for ReleaseOut {
    fn from(release: Release) -> Self {
        Self {
            download_url: format!("/app-releases/{}/download", release.id),
            id: release.id,
            platform: release.platform,
            version: release.version,
            size_bytes: release.size_bytes,
            sha256: release.sha256,
            blake3: release.blake3,
            notes: release.changelog,
            signature: release.signature,
            uploaded_at: release.uploaded_at,
        }
    }
}

/// The numbers of a version, so `0.10.0` comes after `0.9.9`.
fn version_key(release: &Release) -> Result<Vec<u64>, ApiError> {
    let number = |part: &str| part.parse().ok();
    let key: Option<Vec<u64>> = release.version.split('.').map(number).collect();
    let wrong = || ApiError::Crash(format!("release {} has no version number", release.id));
    key.ok_or_else(wrong)
}

/// The releases with their keys, highest version first, the earlier upload first of equals.
fn newest_first(releases: Vec<Release>) -> Result<Vec<Release>, ApiError> {
    let keyed = releases
        .into_iter()
        .map(|release| Ok((version_key(&release)?, release)));
    let mut keyed: Vec<_> = keyed.collect::<Result<_, ApiError>>()?;
    keyed.sort_by(|one, other| other.0.cmp(&one.0));
    Ok(keyed.into_iter().map(|(_, release)| release).collect())
}

/// The newest release for a kind of phone.
pub(crate) async fn latest(call: Call) -> Answer {
    let mut query = call.query();
    let platform = query.required("platform", &Choice::literal(&PLATFORMS));
    query.finish()?;
    let mut work = call.app.database.begin().await?;
    let releases = work.releases(Some(platform)).await?;
    let none = ApiError::Refused(StatusCode::NOT_FOUND, "No release for this platform");
    let newest = newest_first(releases)?.into_iter().next().ok_or(none)?;
    json(StatusCode::OK, &ReleaseOut::from(newest))
}

/// The number of the release a path names.
fn asked_release(call: &Call) -> Result<i64, ApiError> {
    let mut path = call.path();
    let id = path.required("release_id", &Whole::any());
    path.finish()?;
    Ok(id)
}

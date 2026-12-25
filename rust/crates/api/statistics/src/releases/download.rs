/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:12:34.326030
+ Revised: 	2026/12/25 17:24:59.249457
*/

//! `GET /app-releases/{release_id}/download`: the file, or the part of it still missing.

use std::io::{self, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

use axum::body::Body;
use axum::http::StatusCode;
use axum::http::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, HeaderName,
    HeaderValue, IF_RANGE, LAST_MODIFIED, RANGE,
};
use axum::response::Response;
use chrono::{DateTime, Utc};
use futures_util::stream;
use renar_api_shared::{Answer, ApiError, Asked, Call, plain};
use renar_platform_database::statistics::Release;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::asked_release;
use super::range::{Unusable, Wanted, wanted};
use super::store::file_of;

const CHUNK: usize = 64 * 1024;
const KIND: &str = "application/vnd.android.package-archive";
const MISSING: &str = "Release file is missing on the server";

/// What a file is told apart by.
struct Stamp {
    size: u64,
    /// The file is named by its content, so its hash is its tag.
    tag: String,
    modified: String,
}

fn set(response: &mut Response, name: HeaderName, value: &str) -> Result<(), ApiError> {
    let value = HeaderValue::from_str(value)
        .map_err(|error| ApiError::Crash(format!("{name} can't be sent: {error}")))?;
    response.headers_mut().insert(name, value);
    Ok(())
}

fn http_date(moment: SystemTime) -> String {
    let moment = DateTime::<Utc>::from(moment);
    moment.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

/// The part asked for. An `If-Range` naming another file than this one asks for the whole.
fn part_asked(asked: &Asked, stamp: &Stamp) -> Result<Wanted, Unusable> {
    let is_other = asked
        .header(IF_RANGE)
        .is_some_and(|given| given != stamp.tag && given != stamp.modified);
    match asked.header(RANGE) {
        Some(header) if !is_other => wanted(&header, stamp.size),
        _ => Ok(Wanted::Whole),
    }
}

fn refusal(unusable: Unusable, size: u64) -> Answer {
    let text = "text/plain; charset=utf-8";
    match unusable {
        Unusable::Malformed(words) => Ok(plain(StatusCode::BAD_REQUEST, text, words)),
        Unusable::Beyond => {
            let status = StatusCode::RANGE_NOT_SATISFIABLE;
            let mut response = plain(status, text, Body::empty());
            set(&mut response, CONTENT_RANGE, &format!("bytes */{size}"))?;
            Ok(response)
        }
    }
}

/// The bytes of a file from `start`, `length` of them, read as they are sent.
async fn body(path: &Path, (start, length): (u64, u64)) -> io::Result<Body> {
    let mut file = File::open(path).await?;
    file.seek(SeekFrom::Start(start)).await?;
    let chunks = stream::try_unfold(file.take(length), |mut file| async move {
        let mut chunk = vec![0; CHUNK];
        let read = file.read(&mut chunk).await?;
        chunk.truncate(read);
        Ok::<_, io::Error>((read > 0).then_some((chunk, file)))
    });
    Ok(Body::from_stream(chunks))
}

/// The answer with the file, or with one part of it.
async fn answer(path: &Path, stamp: &Stamp, part: Wanted) -> Answer {
    let (status, start, end) = match part {
        Wanted::Whole => (StatusCode::OK, 0, stamp.size),
        Wanted::Part { start, end } => (StatusCode::PARTIAL_CONTENT, start, end),
    };
    let bytes = body(path, (start, end - start)).await;
    let bytes =
        bytes.map_err(|error| ApiError::Crash(format!("a release can't be read: {error}")))?;
    let mut response = plain(status, KIND, bytes);
    set(&mut response, ACCEPT_RANGES, "bytes")?;
    set(&mut response, CONTENT_LENGTH, &(end - start).to_string())?;
    set(&mut response, LAST_MODIFIED, &stamp.modified)?;
    set(&mut response, ETAG, &stamp.tag)?;
    if status == StatusCode::PARTIAL_CONTENT {
        let range = format!("bytes {start}-{}/{}", end - 1, stamp.size);
        set(&mut response, CONTENT_RANGE, &range)?;
    }
    Ok(response)
}

async fn stamp(path: &Path, release: &Release) -> Option<Stamp> {
    let file = tokio::fs::metadata(path).await.ok()?;
    let modified = file.modified().ok()?;
    file.is_file().then(|| Stamp {
        size: file.len(),
        tag: format!("\"{}\"", release.blake3),
        modified: http_date(modified),
    })
}

/// Sends a release's file under a name that says its version and kind of phone.
pub(crate) async fn download(call: Call) -> Answer {
    let id = asked_release(&call)?;
    let mut work = call.app.database.begin().await?;
    let unknown = ApiError::Refused(StatusCode::NOT_FOUND, "No such release");
    let release = work.release(id).await?.ok_or(unknown)?;
    drop(work);
    let path = file_of(&call.app, &release.blake3);
    let Some(stamp) = stamp(&path, &release).await else {
        let Release {
            id,
            platform,
            version,
            ..
        } = &release;
        let shown = path.display();
        tracing::error!("app release {id} ({platform} {version}) has no file at {shown}");
        let status = StatusCode::INTERNAL_SERVER_ERROR;
        return Err(ApiError::Refused(status, MISSING));
    };
    let part = match part_asked(&call.asked, &stamp) {
        Ok(part) => part,
        Err(unusable) => return refusal(unusable, stamp.size),
    };
    let mut response = answer(&path, &stamp, part).await?;
    let abi = release.platform.strip_prefix("android-");
    let abi = abi.unwrap_or(&release.platform);
    let name = format!(
        "attachment; filename=\"renar-{}-{abi}.apk\"",
        release.version
    );
    set(&mut response, CONTENT_DISPOSITION, &name)?;
    Ok(response)
}

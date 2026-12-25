/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.202944
+ Revised: 	2026/12/25 19:45:11.827807
*/

//! The routes of exports. Anyone may take their data along, also a banned account; premium only
//! waits less, for its turn and for the next one.

mod account;
mod activity;
mod build;
mod library;
mod people;
mod queue;
mod write;

use std::io;
use std::path::PathBuf;

use axum::body::Body;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_LENGTH};
use axum::http::{HeaderValue, StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::stream;
use renar_api_shared::{Answer, ApiError, App, Call, json, plain};
use renar_platform_database::Account;
use renar_platform_database::transfers::ExportJob;
use serde::Serialize;
use tokio::fs::File;
use tokio::io::AsyncReadExt;

use queue::{Exports, Live};

const IN_PROGRESS: ApiError =
    ApiError::Refused(StatusCode::CONFLICT, "An export is already in progress");
const NOT_READY: ApiError =
    ApiError::Refused(StatusCode::NOT_FOUND, "No export ready for this account");
const INTERRUPTED: &str = "Export was interrupted by a server restart. Please request it again.";
const CHUNK: usize = 64 * 1024;

#[derive(Serialize)]
struct Asked {
    status: &'static str,
}

#[derive(Serialize)]
struct StatusOut {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Where someone's export is.
fn file_of(app: &App, user: i32) -> PathBuf {
    let folder = app.settings.media_dir.join("exports");
    folder.join(format!("{user}.7z"))
}

/// How long an export stays, and so how long it is until the next one.
fn kept_for(account: &Account) -> TimeDelta {
    TimeDelta::days(if account.is_premium(Utc::now()) { 1 } else { 7 })
}

fn failure(job: &ExportJob) -> Option<&String> {
    job.error.as_ref().filter(|error| !error.is_empty())
}

/// Until when an export can be downloaded. None when it can't: the row alone doesn't tell, its
/// file may be gone.
async fn ready_until(
    app: &App,
    (job, account): (Option<&ExportJob>, &Account),
) -> Option<DateTime<Utc>> {
    let job = job.filter(|job| job.finished && failure(job).is_none())?;
    let until = job.completed_at? + kept_for(account);
    if Utc::now() >= until {
        return None;
    }
    let file = tokio::fs::metadata(file_of(app, job.user_id)).await;
    file.is_ok_and(|file| file.is_file()).then_some(until)
}

fn some(count: i64, what: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {what}{plural}")
}

/// `in 6 days, 20 hours (2026-08-02 12:34 UTC)`.
fn wait_until(until: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let left = (until - now).max(TimeDelta::zero());
    let (days, hours) = (left.num_days(), left.num_hours() % 24);
    let days_left = (days > 0).then(|| some(days, "day"));
    let hours_left = (hours > 0 || days == 0).then(|| some(hours, "hour"));
    let left: Vec<String> = days_left.into_iter().chain(hours_left).collect();
    let (left, moment) = (left.join(", "), until.format("%Y-%m-%d %H:%M"));
    format!("in {left} ({moment} UTC)")
}

/// Asks for an export.
pub async fn ask(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in_even_banned(&call.asked).await?;
    let exports = call.app.memory::<Exports>();
    if exports.live(account.id).is_some() {
        return Err(IN_PROGRESS);
    }
    let job = work.export_job(account.id).await?;
    if let Some(until) = ready_until(&call.app, (job.as_ref(), &account)).await {
        let wait = wait_until(until, Utc::now());
        let told = format!("You already have a ready export. You can request a new one {wait}.");
        return Err(ApiError::Explained(StatusCode::TOO_MANY_REQUESTS, told));
    }
    if job.is_some() {
        work.queue_export_again(account.id).await?;
    } else if !work.add_export_job(account.id).await? {
        return Err(IN_PROGRESS);
    }
    work.commit().await?;
    let is_premium = account.is_premium(Utc::now());
    queue::add(&call.app, (account.id, is_premium));
    json(StatusCode::ACCEPTED, &Asked { status: "queued" })
}

fn state(state: &'static str) -> StatusOut {
    StatusOut { state, error: None }
}

fn failed(error: &str) -> StatusOut {
    StatusOut {
        state: "failed",
        error: Some(error.to_owned()),
    }
}

/// How someone's export stands.
pub async fn status(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in_even_banned(&call.asked).await?;
    let told = match call.app.memory::<Exports>().live(account.id) {
        Some(Live::Waiting) => state("queued"),
        Some(Live::Building) => state("processing"),
        None => {
            let job = work.export_job(account.id).await?;
            match &job {
                None => state("never_requested"),
                Some(job) if !job.finished => failed(INTERRUPTED),
                Some(job) => match failure(job) {
                    Some(error) => failed(error),
                    None if ready_until(&call.app, (Some(job), &account))
                        .await
                        .is_some() =>
                    {
                        state("ready")
                    }
                    None => state("never_requested"),
                },
            }
        }
    };
    json(StatusCode::OK, &told)
}

/// The bytes of an open file, read as they are sent.
fn body(file: File) -> Body {
    Body::from_stream(stream::try_unfold(file, |mut file| async move {
        let mut chunk = vec![0; CHUNK];
        let read = file.read(&mut chunk).await?;
        chunk.truncate(read);
        Ok::<_, io::Error>((read > 0).then_some((chunk, file)))
    }))
}

/// Sends the export, named by the moment it was made. The file is opened once: it may be deleted
/// while it is sent, and still arrives whole.
pub async fn download(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in_even_banned(&call.asked).await?;
    let job = work.export_job(account.id).await?;
    drop(work);
    let until = ready_until(&call.app, (job.as_ref(), &account)).await;
    until.ok_or(NOT_READY)?;
    let broken = |error: io::Error| ApiError::Crash(format!("an export can't be read: {error}"));
    let file = match File::open(file_of(&call.app, account.id)).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(NOT_READY),
        opened => opened.map_err(broken)?,
    };
    let about = file.metadata().await.map_err(broken)?;
    let made = DateTime::<Utc>::from(about.modified().map_err(broken)?);
    let name = made.format("renar-export-%Y%m%d-%H%M%S.7z");
    let name = HeaderValue::from_str(&format!("attachment; filename=\"{name}\""));
    let name = name.map_err(|error| ApiError::Crash(error.to_string()))?;
    let mut response = plain(StatusCode::OK, "application/x-7z-compressed", body(file));
    let headers = response.headers_mut();
    headers.insert(CONTENT_LENGTH, HeaderValue::from(about.len()));
    headers.insert(CONTENT_DISPOSITION, name);
    Ok(response)
}

/// Deletes someone's export from the disk, for when their account or its row goes. One that isn't
/// there is no failure; any other is for the operator, and stops nobody.
pub async fn delete_export(app: &App, user: i32) {
    let file = file_of(app, user);
    match tokio::fs::remove_file(&file).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            let file = file.display();
            tracing::error!("could not delete export file {file}; delete it by hand: {error}");
        }
        _ => {}
    }
}

/// Whether an export has had its time: a ready one since it was made, a failed one since it was
/// asked for.
fn is_due(job: &ExportJob, account: &Account) -> bool {
    let since = if failure(job).is_some() {
        Some(job.queued_at)
    } else {
        job.completed_at
    };
    let is_over = since.is_none_or(|since| Utc::now() >= since + kept_for(account));
    job.finished && is_over
}

/// Deletes one if its time is still over once nobody else can change it: its owner may have asked
/// for another meanwhile.
async fn purge(app: &App, user: i32) -> Result<bool, ApiError> {
    let mut work = app.database.begin().await?;
    let (Some(job), Some(account)) = (work.hold_export_job(user).await?, work.account(user).await?)
    else {
        return Ok(false);
    };
    if !is_due(&job, &account) {
        return Ok(false);
    }
    delete_export(app, user).await;
    work.delete_export_job(user).await?;
    work.commit().await?;
    Ok(true)
}

/// Deletes the exports whose time is over, for the daily upkeep. Gives how many.
///
/// # Errors
///
/// When the database fails.
pub async fn purge_expired_exports(app: &App) -> Result<usize, ApiError> {
    // The shortest time any is kept; whose is over is decided one by one.
    let latest = Utc::now() - TimeDelta::days(1);
    let mut work = app.database.begin().await?;
    let users = work.exports_ended_before(latest).await?;
    drop(work);
    let mut purged = 0;
    for user in users {
        purged += usize::from(purge(app, user).await?);
    }
    Ok(purged)
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeDelta};

    use super::wait_until;

    #[test]
    fn a_wait_is_told_in_days_and_hours() {
        let now = DateTime::from_timestamp(1_785_600_000, 0).expect("a moment");
        for (days, hours, minutes, told) in [
            (6, 20, 5, "in 6 days, 20 hours (2026-08-08 12:05 UTC)"),
            (1, 1, 0, "in 1 day, 1 hour (2026-08-02 17:00 UTC)"),
            (2, 0, 30, "in 2 days (2026-08-03 16:30 UTC)"),
            (0, 0, 30, "in 0 hours (2026-08-01 16:30 UTC)"),
            (0, -1, 0, "in 0 hours (2026-08-01 15:00 UTC)"),
        ] {
            let left =
                TimeDelta::days(days) + TimeDelta::hours(hours) + TimeDelta::minutes(minutes);
            assert_eq!(wait_until(now + left, now), told);
        }
    }
}

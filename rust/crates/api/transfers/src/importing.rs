/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.798047
+ Revised: 	2026/12/29 15:33:54.282225
*/

//! The routes of imports: a file comes in, is looked into, and is imported after the answer.

use std::path::PathBuf;
use std::sync::Arc;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Place, Problem, Text, aside, json};
use renar_platform_database::transfers::ImportJob;
use renar_platform_database::{Failure, Work};
use serde::Serialize;
use serde_json::Value;
use tokio::fs::File;
use tokio::time::Instant;

use crate::archives::patience::{Patience, in_turn};
use crate::jobs::{Claimed, Imports, Progress, Reporter, Source};
use crate::limits::{LONGEST_COMING_IN, LONGEST_IMPORT, MOST_UPLOADED};
use crate::refusal::Refusal;
use crate::renar;
use crate::scratch::Scratch;
use crate::tv_time;

const RUNNING: ApiError = ApiError::Refused(StatusCode::CONFLICT, "An import is already running");
const BUSY: ApiError = ApiError::Refused(
    StatusCode::TOO_MANY_REQUESTS,
    "Too many imports running right now. Please try again shortly.",
);
const TOO_SLOW: ApiError = ApiError::Refused(
    StatusCode::REQUEST_TIMEOUT,
    "The upload took too long. Please try again on a faster connection.",
);
const TOO_LARGE: ApiError = ApiError::Refused(StatusCode::PAYLOAD_TOO_LARGE, "File too large");
const UNKNOWN: ApiError =
    ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, "Unrecognized export file");
const INTERRUPTED: &str = "Import was interrupted by a server restart. Please re-run it.";

#[derive(Serialize)]
struct SourceOut {
    kind: &'static str,
    label: &'static str,
}

#[derive(Serialize)]
struct StartedOut {
    status: &'static str,
    kind: &'static str,
}

#[derive(Serialize)]
struct StatusOut {
    stage: &'static str,
    finished: bool,
    error: Option<String>,
    summary: Option<Value>,
    done: usize,
    total: usize,
    kind: Option<String>,
}

/// Refuses to go on once the account is gone or banned.
pub async fn require_active(work: &mut Work, user: i32) -> Result<(), Refusal> {
    match work.is_suspended(user).await? {
        Some(false) => Ok(()),
        Some(true) => Err(Refusal::AccountBanned),
        None => Err(Refusal::AccountGone),
    }
}

/// When an import has to end, and when it began.
#[derive(Debug, Clone, Copy)]
pub struct Deadline {
    end: Instant,
    began: DateTime<Utc>,
}

impl Deadline {
    /// For one that begins now.
    pub fn from_now() -> Self {
        Self {
            end: Instant::now() + LONGEST_IMPORT,
            began: Utc::now(),
        }
    }

    fn check(self) -> Result<(), Refusal> {
        if Instant::now() >= self.end {
            return Err(Refusal::TooLong);
        }
        Ok(())
    }
}

/// Begins one step of an import, for as long as its account may do anything and it isn't over time.
/// What was committed before stays, so each step leaves what it writes right: no other may follow.
pub async fn begin((app, user): (&App, i32), deadline: Deadline) -> Result<Work, Refusal> {
    deadline.check()?;
    let mut work = app.database.begin().await?;
    require_active(&mut work, user).await?;
    Ok(work)
}

async fn restamp_all((app, user): (&App, i32), began: DateTime<Utc>) -> Result<(), Failure> {
    let mut work = app.database.begin().await?;
    let mended = work.restamp_last_watched(user).await?;
    work.raise_watched(user, began).await?;
    work.commit().await?;
    if mended > 0 {
        tracing::info!("{mended} entries of user_id={user} got the date they were last watched");
    }
    Ok(())
}

/// Goes by the watches for when each entry was last watched. An import dates each entry as it writes
/// it; this mends those that an older version left without. It also puts what was watched before what is
/// planned in the lists, which harms nobody when it is missing. `ended` is how the import went until here. It
/// is done however that was, for a banned account too, which may be let in again. What came in may have earned badges,
/// so those are worked out as well.
pub async fn restamp(
    whose: (&App, i32),
    deadline: Deadline,
    ended: Result<(), Refusal>,
) -> Result<(), Refusal> {
    let stamped = restamp_all(whose, deadline.began).await;
    whose.0.watched(whose.1);
    let Err(failure) = stamped else {
        return ended;
    };
    if ended.is_err() {
        // Why the import ended is what its owner is told.
        tracing::error!("the dates of an import can't be put right: {failure}");
        return ended;
    }
    Err(failure.into())
}

/// The same as [`begin`] for a step that moves what the account has to another title: it gives way to requests, so it is
/// done with [`renar_api_shared::patiently`].
pub async fn begin_giving_way(
    (app, user): (&App, i32),
    deadline: Deadline,
) -> Result<Work, Refusal> {
    deadline.check()?;
    let mut work = app.database.begin_giving_way().await?;
    require_active(&mut work, user).await?;
    Ok(work)
}

/// Where files may be from.
pub async fn sources(_: Call) -> Answer {
    let every = Source::EVERY.map(|source| SourceOut {
        kind: source.kind(),
        label: source.label(),
    });
    json(StatusCode::OK, &every)
}

/// A file that came in, on the disk.
pub struct Upload {
    /// The folder of the import, which goes when it ends.
    pub scratch: Arc<Scratch>,
    /// The file.
    pub path: PathBuf,
}

/// What a request brought.
struct Received {
    upload: Upload,
    size: u64,
    /// Where its sender says the file is from.
    claimed: Option<String>,
}

fn unwritten(error: &std::io::Error) -> ApiError {
    ApiError::Crash(format!("an upload has nowhere to go: {error}"))
}

/// What came of an upload, if it is in within the time one may take. What it had on the disk goes
/// with it.
async fn in_time<T>(coming: impl Future<Output = Result<T, ApiError>>) -> Result<T, ApiError> {
    let came = tokio::time::timeout(LONGEST_COMING_IN, coming).await;
    came.unwrap_or(Err(TOO_SLOW))
}

/// Takes the body in. Only what a request says is looked at here, not the file.
async fn receive(call: &mut Call, imports: &Imports) -> Result<Received, ApiError> {
    let media = call.app.settings.media_dir.clone();
    let scratch = aside(move || Scratch::new(&media)).await?;
    let scratch = scratch.map_err(|error| unwritten(&error))?;
    let path = scratch.file("upload");
    let mut file = File::create(&path)
        .await
        .map_err(|error| unwritten(&error))?;
    let mut held = imports.coming_in.take(0).ok_or(BUSY)?;
    let mut room = |bytes| if held.grow(bytes) { Ok(()) } else { Err(BUSY) };
    let place = Place {
        texts: &["claimed_kind", "file"],
        name: "file",
        file: &mut file,
        room: &mut room,
    };
    let mut taken = call.form_with_file(place).await?;
    let claimed = taken.fields.optional("claimed_kind", &Text::any());
    let Some(size) = taken.file_size else {
        let text = taken.fields.optional("file", &Text::any());
        let problem = match text {
            Some(text) => {
                let reason = "Expected UploadFile, received: <class 'str'>";
                Problem::refused(reason, Value::String(text))
            }
            None => Problem::new("missing", "Field required", Value::Null),
        };
        return Err(ApiError::Invalid(vec![problem.under("file").under("body")]));
    };
    Ok(Received {
        upload: Upload {
            scratch: Arc::new(scratch),
            path,
        },
        size,
        claimed,
    })
}

/// Where a file is from, by what is in it, and why it isn't read if it isn't.
type Found = Option<(Source, Result<(), Refusal>)>;

fn found(path: &std::path::Path, patience: &Patience) -> Result<Found, Refusal> {
    if let Some(checked) = renar::recognise(path, patience)? {
        return Ok(Some((Source::Renar, checked)));
    }
    let is_tv_time = tv_time::recognise(path, patience)?;
    Ok(is_tv_time.then_some((Source::TvTime, Ok(()))))
}

fn mismatch(source: Source, claimed: &str) -> ApiError {
    let known = Source::EVERY.into_iter().find(|one| one.kind() == claimed);
    let claimed = known.map_or(claimed, |known| known.label());
    let label = source.label();
    ApiError::Explained(
        StatusCode::UNPROCESSABLE_ENTITY,
        format!("This looks like a {label} export, not {claimed}."),
    )
}

/// Looks into the file. The source it is from, if it is one that can be imported.
async fn look(imports: &Imports, received: &Received) -> Result<Source, ApiError> {
    let _look = imports.looks.try_acquire().map_err(|_| BUSY)?;
    if received.size > MOST_UPLOADED {
        return Err(TOO_LARGE);
    }
    let path = received.upload.path.clone();
    let looked = in_turn(&imports.readers, move |patience| found(&path, patience)).await;
    let looked = looked.inspect_err(|refusal| {
        tracing::info!("upload refused while reading it: {}", refusal.outcome());
    });
    let (source, checked) = looked?.ok_or(UNKNOWN)?;
    let claimed = received.claimed.as_deref();
    if let Some(claimed) = claimed.filter(|claimed| *claimed != source.kind()) {
        return Err(mismatch(source, claimed));
    }
    checked?;
    Ok(source)
}

/// Runs an import to its end. One that panics has failed: its owner isn't told for ever that it
/// runs.
async fn run(app: App, (reporter, source): (Reporter, Source), upload: Upload) {
    reporter.save_start().await;
    let of_the_run = reporter.clone();
    let running = tokio::spawn(async move {
        match source {
            Source::Renar => renar::run(&app, &of_the_run, upload).await,
            Source::TvTime => tv_time::run(&app, &of_the_run, upload).await,
        }
    });
    if let Err(error) = running.await {
        let crash = ApiError::Crash(format!("an import ended early: {error}"));
        reporter.end(Err(crash.into()), Value::Null).await;
    }
}

/// Takes a file and imports it once this has answered.
pub async fn import(mut call: Call) -> Answer {
    // The connection isn't kept while the file comes in.
    let user = call.app.signed_in(&call.asked).await?.1.id;
    let imports = call.app.memory::<Imports>();
    let sending = imports.claim(user, Claimed::Sending).ok_or(RUNNING)?;
    let received = in_time(receive(&mut call, &imports)).await?;
    let claim = imports.claim(user, Claimed::Import).ok_or(RUNNING)?;
    drop(sending);
    let kept = received.size.min(MOST_UPLOADED);
    let kept = imports.kept.take(kept).ok_or(BUSY)?;
    let source = look(&imports, &received).await?;
    let slot = imports.slot(source).ok_or(BUSY)?;
    // Nothing is waited for from here on: a caller who hangs up would leave it running for ever.
    let reporter = Reporter::begin(&call.app, (user, source));
    let app = call.app.clone();
    call.app.later(async move {
        run(app.clone(), (reporter, source), received.upload).await;
        // Given back in this order: once the claim is, another file may come.
        drop((kept, slot));
        drop(claim);
        // However it went: one that stopped halfway has changed the library too.
        app.events.publish(user, "library_changed");
    });
    let started = StartedOut {
        status: "started",
        kind: source.kind(),
    };
    json(StatusCode::ACCEPTED, &started)
}

impl StatusOut {
    fn live((source, progress): (Source, Progress)) -> Self {
        Self {
            stage: progress.stage,
            finished: progress.finished,
            error: progress.error.map(str::to_owned),
            summary: progress.summary,
            done: progress.done,
            total: progress.total,
            kind: Some(source.kind().to_owned()),
        }
    }

    /// What the database has of an import this server knows nothing of. One that didn't end was
    /// under way when the server stopped.
    fn stored(job: Option<ImportJob>) -> Self {
        let mut told = Self {
            stage: "Never run",
            finished: true,
            error: None,
            summary: None,
            done: 0,
            total: 0,
            kind: None,
        };
        let Some(job) = job else {
            return told;
        };
        told.kind = Some(job.kind);
        if job.finished {
            told.stage = if job.error.as_deref().unwrap_or_default().is_empty() {
                "Done"
            } else {
                "Failed"
            };
            (told.error, told.summary) = (job.error, job.summary);
        } else {
            told.stage = "Failed";
            told.error = Some(INTERRUPTED.to_owned());
        }
        told
    }
}

/// How far someone's import is, or how their last one went.
pub async fn status(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let live = call.app.memory::<Imports>().progress(account.id);
    let told = match live {
        Some(live) => StatusOut::live(live),
        None => StatusOut::stored(work.last_import(account.id).await?),
    };
    json(StatusCode::OK, &told)
}

#[cfg(test)]
mod tests;

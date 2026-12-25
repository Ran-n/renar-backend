/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.006546
+ Revised: 	2026/12/25 14:35:50.006546
*/

//! What the server does on its own, beside answering.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use renar_platform_database::{Failure, Outcome};

use crate::App;
use crate::counter::size;

const SETTINGS_EVERY: Duration = Duration::from_secs(5);
const SETTINGS_AGAIN: Duration = Duration::from_secs(1);
const TIDY_EVERY: Duration = Duration::from_mins(1);
const COUNTS_EVERY: Duration = Duration::from_secs(5);
/// The chore's name in the panel, where an admin can turn it off or change how often it is done.
const STRIKE_CLEANUP: &str = "strike_cleanup";
const STRIKES_EVERY_MINUTES: i32 = 60;
const STRIKES_KEPT: TimeDelta = TimeDelta::days(30);

/// Reads the site's settings again.
///
/// # Errors
///
/// When the database fails; the last ones stay in force.
pub async fn load_site_settings(app: &App) -> Result<(), Failure> {
    let read = app.database.site_settings(&app.settings.seeds).await;
    let settings = read.inspect_err(|failure| {
        app.database.heal(failure);
        tracing::error!("the site's settings can't be read, the last ones stay: {failure}");
    })?;
    app.site.set(settings);
    Ok(())
}

/// Keeps the site's settings fresh, for ever. A failure is tried again soon.
pub async fn keep_site_settings(app: App) {
    let mut pause = SETTINGS_EVERY;
    loop {
        tokio::time::sleep(pause).await;
        let read = load_site_settings(&app).await;
        pause = if read.is_ok() {
            SETTINGS_EVERY
        } else {
            SETTINGS_AGAIN
        };
    }
}

/// Writes the counted calls down. False when some still wait to be.
pub async fn write_counts(app: &App) -> bool {
    let batch = app.counter.take();
    if batch.is_empty() {
        return true;
    }
    let Err(failure) = app.database.add_usage(&batch).await else {
        app.counter.written();
        return true;
    };
    app.database.heal(&failure);
    tracing::error!(
        "{} calls can't be counted now, they wait: {failure}",
        size(&batch)
    );
    for dropped in app.counter.failed() {
        tracing::error!(
            "{} calls waited too long and won't be counted",
            size(&dropped)
        );
    }
    false
}

/// Writes the counted calls down every few seconds, for ever.
pub async fn keep_counts(app: App) {
    loop {
        tokio::time::sleep(COUNTS_EVERY).await;
        write_counts(&app).await;
    }
}

/// Forgets, for ever, what the guard no longer needs: old counts every minute, and offences
/// nobody added to for a month every hour.
pub async fn keep_tidy(app: App) {
    let mut last = None;
    loop {
        let (site, now) = (app.site(), Utc::now());
        app.door.sweep(&site.limits, now);
        app.budgets.sweep(&site.limits, now);
        if let Err(failure) = forget_strikes(&app, &mut last).await {
            app.database.heal(&failure);
            tracing::error!("old offences can't be forgotten: {failure}");
        }
        tokio::time::sleep(TIDY_EVERY).await;
    }
}

async fn forget_strikes(app: &App, last: &mut Option<DateTime<Utc>>) -> Result<(), Failure> {
    let state = app.database.task_state(STRIKE_CLEANUP).await?;
    let pause = TimeDelta::minutes(
        state
            .interval_minutes
            .unwrap_or(STRIKES_EVERY_MINUTES)
            .into(),
    );
    let started = Utc::now();
    if !state.enabled || last.is_some_and(|last| started - last < pause) {
        return Ok(());
    }
    *last = Some(started);
    let forgotten = app.database.forget_strikes(started - STRIKES_KEPT).await;
    let (status, detail) = match &forgotten {
        Ok(count) => ("ok", format!("{count} strikes dropped")),
        Err(_) => ("error", "cleanup failed, see server logs".to_owned()),
    };
    app.database
        .record_run(
            STRIKE_CLEANUP,
            &Outcome {
                started,
                status,
                detail,
            },
        )
        .await?;
    forgotten.map(drop)
}

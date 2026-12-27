/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.006546
+ Revised: 	2026/12/27 18:04:51.221859
*/

//! What the server does on its own, beside answering.

use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use renar_platform_database::{Failure, Outcome};

use crate::App;
use crate::counter::{narrowed, size};

const SETTINGS_EVERY: Duration = Duration::from_secs(5);
const SETTINGS_AGAIN: Duration = Duration::from_secs(1);
const TIDY_EVERY: Duration = Duration::from_mins(1);
/// How often a server with little to do writes its counts down.
const COUNTS_EVERY: Duration = Duration::from_secs(5);
/// How many calls in that time make it wait and write them together, and how long at most.
const BUSY: i64 = 100;
const COUNTS_AT_LEAST: Duration = Duration::from_mins(1);
/// How many rows about accounts one write has.
const ACCOUNT_ROWS: usize = 5000;
/// How often what is owed to many accounts is looked for.
const SHARED_EVERY: Duration = Duration::from_secs(5);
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
    let batch = narrowed(app.counter.take(), ACCOUNT_ROWS);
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

/// Whether the counts are written now or gathered for longer.
fn is_time_to_count(waiting: i64, since: Duration) -> bool {
    waiting < BUSY || since >= COUNTS_AT_LEAST
}

/// Writes the counted calls down, for ever: every few seconds while there are few, and every minute
/// on a busy server, where many calls of one account become one row.
pub async fn keep_counts(app: App) {
    let mut last = Instant::now();
    loop {
        tokio::time::sleep(COUNTS_EVERY).await;
        if is_time_to_count(app.counter.waiting(), last.elapsed()) {
            write_counts(&app).await;
            last = Instant::now();
        }
    }
}

/// Goes on with what a change of a title meant for more accounts than fit in one transaction, until
/// nothing is left.
async fn share_out(app: &App) -> Result<(), Failure> {
    while app.database.settle_more().await? {}
    while app.database.hand_out_minutes().await? > 0 {}
    Ok(())
}

/// The same for ever. What fails is still written down, and tried again.
pub async fn keep_shared_out(app: App) {
    loop {
        if let Err(failure) = share_out(&app).await {
            app.database.heal(&failure);
            tracing::error!("what many accounts are owed can't be handed out now: {failure}");
        }
        tokio::time::sleep(SHARED_EVERY).await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_server_gathers_its_counts_for_a_minute() {
        let (short, long) = (COUNTS_EVERY, COUNTS_AT_LEAST);
        assert!(is_time_to_count(BUSY - 1, short), "a quiet one doesn't");
        assert!(!is_time_to_count(BUSY, short));
        assert!(is_time_to_count(BUSY, long));
    }
}

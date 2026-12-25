/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.321013
+ Revised: 	2026/12/25 20:06:21.585432
*/

//! `site-task` and `site-task-interval`: which background tasks run, and how often.

use renar_api_panel::Switch;
use renar_api_shared::App;
use renar_platform_database::upkeep::{INTERVALS, TASKS, TaskSpec};

use super::arguments::choice;
use super::{Called, Command, Refusal, Said, needed, number, refused};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "site-task",
        takes: "[KEY [on|off]]",
        about: "Show the background tasks, or switch one on or off.",
        work: |called| Box::pin(task(called)),
    },
    Command {
        name: "site-task-interval",
        takes: "KEY MINUTES",
        about: "Set how often a background task runs.",
        work: |called| Box::pin(interval(called)),
    },
];

pub const SEEN_SOON: &str = "The running server uses it within 5 seconds.";

/// Which way something is to be switched.
pub fn state(given: &str) -> Result<Switch, Refusal> {
    let is_on = choice("state", given, &["off", "on"])? == "on";
    Ok(if is_on { Switch::On } else { Switch::Off })
}

async fn line(app: &App, task: &TaskSpec) -> Result<String, Refusal> {
    let state = app.database.task_state(task.key).await?;
    let is_on = if state.enabled { "on" } else { "off" };
    let minutes = state.interval_minutes.unwrap_or(task.interval_minutes);
    Ok(format!("{} = {is_on}, every {minutes} min", task.key))
}

fn known(key: &str) -> Result<&'static TaskSpec, Refusal> {
    TaskSpec::named(key).ok_or_else(|| refused("Unknown periodic task"))
}

async fn task(called: Called) -> Said {
    let [key, to] = called.at_most()?;
    let app = &called.app;
    let Some(key) = key else {
        let mut lines = Vec::with_capacity(TASKS.len());
        for task in &TASKS {
            lines.push(line(app, task).await?);
        }
        return Ok(lines.join("\n"));
    };
    let (to, task) = (to.map(state).transpose()?, known(key)?);
    match to {
        None => return line(app, task).await,
        Some(Switch::On) => app.database.enable_task(task).await?,
        Some(Switch::Off) => app.database.disable_task(task).await?,
    }
    tracing::info!("admin=shell switched periodic task {key}");
    Ok(format!("{}\n{SEEN_SOON}", line(app, task).await?))
}

async fn interval(called: Called) -> Said {
    let [key, minutes] = called.at_most()?;
    let key = needed("key", key)?;
    let minutes: i32 = number("minutes", minutes)?;
    let task = known(key)?;
    if !INTERVALS.contains(&minutes) {
        let (least, most) = (INTERVALS.start(), INTERVALS.end());
        return Err(refused(format!(
            "The interval must be {least}-{most} minutes"
        )));
    }
    let app = &called.app;
    app.database.set_task_interval(task, minutes).await?;
    tracing::info!("admin=shell set periodic task {key} interval={minutes} min");
    Ok(format!("{}\n{SEEN_SOON}", line(app, task).await?))
}

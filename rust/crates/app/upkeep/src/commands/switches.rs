/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.321013
+ Revised: 	2026/12/25 18:37:27.321013
*/

//! `site-task` and `site-task-interval`: which background tasks run, and how often.

use renar_api_shared::App;
use renar_platform_database::upkeep::{INTERVALS, TASKS, TaskSpec};

use super::{Called, Refusal, Said, needed, number, refused, wrong};

const SEEN_SOON: &str = "The running server uses it within 5 seconds.";

async fn line(app: &App, task: &TaskSpec) -> Result<String, Refusal> {
    let state = app.database.task_state(task.key).await?;
    let is_on = if state.enabled { "on" } else { "off" };
    let minutes = state.interval_minutes.unwrap_or(task.interval_minutes);
    Ok(format!("{} = {is_on}, every {minutes} min", task.key))
}

fn known(key: &str) -> Result<&'static TaskSpec, Refusal> {
    TaskSpec::named(key).ok_or_else(|| refused("Unknown periodic task"))
}

pub async fn task(called: Called) -> Said {
    let [key, state] = called.at_most()?;
    let app = &called.app;
    let Some(key) = key else {
        let mut lines = Vec::with_capacity(TASKS.len());
        for task in &TASKS {
            lines.push(line(app, task).await?);
        }
        return Ok(lines.join("\n"));
    };
    match state {
        None => return line(app, known(key)?).await,
        Some("on") => app.database.enable_task(known(key)?).await?,
        Some("off") => app.database.disable_task(known(key)?).await?,
        Some(other) => {
            let reason = format!("argument state: invalid choice: '{other}' (choose from off, on)");
            return Err(wrong(reason));
        }
    }
    tracing::info!("admin=shell switched periodic task {key}");
    Ok(format!("{}\n{SEEN_SOON}", line(app, known(key)?).await?))
}

pub async fn interval(called: Called) -> Said {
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

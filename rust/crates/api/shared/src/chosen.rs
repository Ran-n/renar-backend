/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:41:29.663652
+ Revised: 	2026/12/28 04:41:29.663652
*/

//! What an operator chose for each periodic task, on or off and how often. One query every few seconds
//! reads it for all of them, and each is woken when something changed.

use std::collections::HashMap;
use std::time::Duration;

use renar_platform_database::{Failure, TaskState};
use tokio::sync::watch;

use crate::App;

/// How often it is read. The commands and the user guide promise that a running server follows within
/// that time.
const LOOK_EVERY: Duration = Duration::from_secs(5);

type States = HashMap<String, TaskState>;

/// As it was read last. None until it could be read.
#[derive(Default)]
struct Chosen(watch::Sender<Option<States>>);

/// What was chosen for one task, for whoever does it.
pub struct ChosenTask {
    key: &'static str,
    states: watch::Receiver<Option<States>>,
}

impl ChosenTask {
    /// The present choice; a task never touched is on. While it can't be read the last answer counts, and
    /// without any the task is off, so one that was turned off never runs for want of a database.
    #[must_use]
    pub fn now(&mut self) -> TaskState {
        let states = self.states.borrow_and_update();
        let enabled = states.is_some();
        let chosen = states.as_ref().and_then(|states| states.get(self.key));
        chosen.copied().unwrap_or(TaskState {
            enabled,
            interval_minutes: None,
        })
    }

    /// Waits until something was chosen since [`ChosenTask::now`], for this task or another.
    pub async fn change(&mut self) {
        if self.states.changed().await.is_err() {
            // The server is gone: nobody chooses anything any more.
            std::future::pending::<()>().await;
        }
    }
}

impl App {
    /// What an operator chooses for a task, from now on. [`keep_chosen_tasks`] keeps it fresh.
    #[must_use]
    pub fn chosen_task(&self, key: &'static str) -> ChosenTask {
        let states = self.memory::<Chosen>().0.subscribe();
        ChosenTask { key, states }
    }
}

/// Reads what was chosen for every task, and wakes them if it changed.
///
/// # Errors
///
/// When the database fails; the last answer stays.
pub async fn load_chosen_tasks(app: &App) -> Result<(), Failure> {
    let read = app.database.task_states().await;
    let states = read.inspect_err(|failure| {
        app.database.heal(failure);
        tracing::error!("which tasks are on can't be read, the last answer stays: {failure}");
    })?;
    app.memory::<Chosen>().0.send_if_modified(|last| {
        let is_new = last.as_ref() != Some(&states);
        *last = Some(states);
        is_new
    });
    Ok(())
}

/// Does that for ever. A failure is logged there and tried again.
pub async fn keep_chosen_tasks(app: App) {
    loop {
        let _logged = load_chosen_tasks(&app).await;
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

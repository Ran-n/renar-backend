/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.343218
+ Revised: 	2026/12/25 19:30:17.180239
*/

//! `/admin/periodic-tasks`: what the server does every so often, how it went, whether it is done
//! at all and how often.

use askama::Template;
use axum::http::StatusCode;
use chrono::TimeDelta;
use renar_api_shared::{Fields, Route, Text, Whole};
use renar_platform_database::panel::TaskRun;
use renar_platform_database::upkeep::{INTERVALS, TASKS, TaskSpec};

use crate::acting::Switch;
use crate::html::{Frame, show_ok, some_stamp, stamp};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::refused;

/// A chore as the page shows it.
struct Card {
    task: &'static TaskSpec,
    is_on: bool,
    minutes: i32,
    status: String,
    colour: &'static str,
    last: String,
    detail: String,
}

impl Card {
    fn new(task: &'static TaskSpec, run: Option<&TaskRun>) -> Self {
        let is_on = run.is_none_or(|run| run.enabled);
        let mut card = Self {
            task,
            is_on,
            minutes: run
                .and_then(|run| run.interval_minutes)
                .unwrap_or(task.interval_minutes),
            status: if is_on { "Never run" } else { "Disabled" }.to_owned(),
            colour: "--off",
            last: some_stamp(None),
            detail: String::new(),
        };
        if let Some(run) = run.filter(|run| run.enabled) {
            card.tell(run);
        }
        card
    }

    /// Says how the last run went, if there was one.
    fn tell(&mut self, run: &TaskRun) {
        let Some(finished) = &run.last_finished_at else {
            return;
        };
        let status = run.last_status.as_deref().unwrap_or_default();
        let (said, colour) = match status {
            "ok" => ("OK", "--green"),
            "error" => ("Error", "--red"),
            "skipped" => ("Skipped", "--off"),
            other => (other, "--off"),
        };
        (self.status, self.colour) = (said.to_owned(), colour);
        self.last = stamp(finished);
        self.detail.clone_from(&run.last_detail);
        if status == "ok" {
            let next = *finished + TimeDelta::minutes(self.minutes.into());
            let next = format!("next around {}", stamp(&next));
            self.detail = if self.detail.is_empty() {
                next
            } else {
                format!("{} · {next}", self.detail)
            };
        }
    }
}

#[derive(Template)]
#[template(path = "site/tasks.html")]
struct TasksPage<'a> {
    frame: Frame<'a>,
    groups: Vec<(&'static str, Vec<Card>)>,
    least: i32,
    most: i32,
}

pub fn routes() -> [Route; 3] {
    [
        page("/admin/periodic-tasks", read),
        form("/admin/periodic-tasks/toggle", switch),
        form("/admin/periodic-tasks/interval", space),
    ]
}

/// The chores by the part of the page they are in, each part where its first one is.
fn grouped(runs: &[TaskRun]) -> Vec<(&'static str, Vec<Card>)> {
    let mut groups: Vec<(&'static str, Vec<Card>)> = Vec::new();
    for task in &TASKS {
        let run = runs.iter().find(|run| run.task_key == task.key);
        let card = Card::new(task, run);
        match groups.iter_mut().find(|(group, _)| *group == task.group) {
            Some((_, cards)) => cards.push(card),
            None => groups.push((task.group, vec![card])),
        }
    }
    groups
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let runs = visit.app.database.begin().await?.task_runs().await?;
    show_ok(&TasksPage {
        frame: Frame {
            root: visit.root(),
            title: "Periodic Tasks",
            icon: "&#x23F1;",
        },
        groups: grouped(&runs),
        least: *INTERVALS.start(),
        most: *INTERVALS.end(),
    })
}

fn known(key: &str) -> Result<&'static TaskSpec, Stop> {
    let unknown = || refused(StatusCode::UNPROCESSABLE_ENTITY, "Unknown periodic task");
    TaskSpec::named(key).ok_or_else(unknown)
}

async fn switch(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let key = form.required("task_key", &Text::any());
    let to = Switch::sent(&form.required("value", &Text::any()));
    form.finish()?;
    let task = known(&key)?;
    match to {
        Switch::On => visit.app.database.enable_task(task).await?,
        Switch::Off => visit.app.database.disable_task(task).await?,
    }
    let (who, is_on) = (&admin.username, to.is_on());
    tracing::info!("admin={who} set periodic task {key} enabled={is_on}");
    Ok(visit.go_to("/periodic-tasks"))
}

async fn space(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let key = form.required("task_key", &Text::any());
    let (least, most) = INTERVALS.into_inner();
    let minutes = form.required("minutes", &Whole::between(least.into(), most.into()));
    form.finish()?;
    let (task, minutes) = (known(&key)?, i32::try_from(minutes).unwrap_or(most));
    let database = &visit.app.database;
    database.set_task_interval(task, minutes).await?;
    let who = &admin.username;
    tracing::info!("admin={who} set periodic task {key} interval={minutes} min");
    Ok(visit.go_to("/periodic-tasks"))
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn run(status: &str, detail: &str) -> TaskRun {
        TaskRun {
            task_key: "strike_cleanup".to_owned(),
            enabled: true,
            interval_minutes: Some(90),
            last_finished_at: DateTime::from_timestamp(1_784_192_700, 0),
            last_status: Some(status.to_owned()),
            last_detail: detail.to_owned(),
        }
    }

    #[test]
    fn a_chore_says_how_it_went_and_when_it_is_next() {
        let task = TASKS.iter().find(|task| task.key == "strike_cleanup");
        let task = task.expect("the chore");
        let card = Card::new(task, Some(&run("ok", "3 dropped")));
        assert_eq!((card.status.as_str(), card.colour), ("OK", "--green"));
        assert_eq!(card.last, "16 Jul 2026 09:05");
        assert_eq!(card.detail, "3 dropped · next around 16 Jul 2026 10:35");
        let card = Card::new(task, Some(&run("error", "it broke")));
        assert_eq!(
            (card.status.as_str(), card.detail.as_str()),
            ("Error", "it broke")
        );
        let mut off = run("ok", "");
        off.enabled = false;
        let card = Card::new(task, Some(&off));
        assert_eq!(
            (card.status.as_str(), card.detail.as_str()),
            ("Disabled", "")
        );
        let card = Card::new(task, None);
        assert_eq!((card.status.as_str(), card.minutes), ("Never run", 60));
    }

    #[test]
    fn each_part_of_the_page_is_there_once() {
        let groups: Vec<_> = grouped(&[]).into_iter().map(|(name, _)| name).collect();
        let expected = ["TV Shows", "Films", "Security", "General", "Books"];
        assert_eq!(groups, expected);
    }
}

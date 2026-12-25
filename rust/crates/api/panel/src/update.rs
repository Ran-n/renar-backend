/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:38:30.536948
+ Revised: 	2026/12/26 00:57:00.241457
*/

//! `/admin/update`: which version runs, which is the newest, and the button that asks for it.
//!
//! The server can't update itself. The button leaves a request for the updater, a program with
//! rights the server doesn't have (`renar-server update`), which trusts nothing that is shown or
//! sent here and finds out everything again.

mod words;

use askama::Template;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{ApiError, App, Route, json};
use renar_outside_forges::{Forges, Release, version_numbers};
use renar_platform_updates::{Last, Phase, Status, Updates};
use serde_json::json as value;

use crate::html::{Frame, show_ok};
use crate::route::{Visit, button, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use words::{Banner, State, banner};

const ICON: &str = include_str!("../templates/icons/update_mark.svg");
/// What shows the operator what the updater did.
const LOG: &str = "journalctl -u renar-update";
const NO_UPDATER: &str = "This server has no updater installed, so it can't update itself: \
    \"Install the Rust server on Linux\" in the user guide says how.";

pub fn routes() -> [Route; 3] {
    [
        page("/admin/update", read),
        page("/admin/update/status", status),
        button("/admin/update", start),
    ]
}

/// What the forges have, and whether it may be installed.
#[derive(Default)]
struct Found {
    release: Option<Release>,
    /// Why nothing can be installed.
    blocked: Option<String>,
    /// Whether asking again later may help.
    is_retryable: bool,
}

impl Found {
    fn blocked(why: impl Into<String>) -> Self {
        Self {
            blocked: Some(why.into()),
            ..Self::default()
        }
    }

    /// The release to install: one that is newer, and that can be.
    fn offered(&self, running: &str) -> Option<&Release> {
        let newest = self.release.as_ref().filter(|_| self.blocked.is_none())?;
        (newest.is_newer_than(running) == Some(true)).then_some(newest)
    }
}

fn updates(app: &App) -> Updates {
    Updates::new(app.settings.update_dir.clone())
}

/// Asks the forges. Whatever goes wrong is told, never taken for "nothing newer".
async fn look(app: &App) -> Found {
    if !updates(app).are_installed() {
        return Found::blocked(NO_UPDATER);
    }
    if version_numbers(app.version).is_none() {
        let running = app.version;
        return Found::blocked(format!(
            "The running version can't be compared: {running:?}"
        ));
    }
    if !app.settings.update_release_url.is_empty() {
        tracing::warn!("UPDATE_RELEASE_URL is ignored: UPDATE_FEEDS is read; remove it");
    }
    let forges = app.memory::<Forges>();
    let release = match forges.latest(&app.settings.update_feeds).await {
        Ok(release) => release,
        Err(why) => {
            return Found {
                is_retryable: true,
                ..Found::blocked(why.to_string())
            };
        }
    };
    let blocked = match release.is_newer_than(app.version) {
        // What there is no need for may lack what it likes.
        Some(false) => None,
        Some(true) | None => release.program().err().map(|why| why.to_string()),
    };
    Found {
        release: Some(release),
        blocked,
        is_retryable: false,
    }
}

#[derive(Template)]
#[template(path = "site/update.html")]
struct UpdatePage<'a> {
    frame: Frame<'a>,
    version: &'static str,
    release: Option<&'a Release>,
    checked: DateTime<Utc>,
    banner: Option<Banner<'a>>,
    state: State<'a>,
}

/// The status to show, unless it was shown already and nobody has to do anything about it.
fn news<'a>(updates: &Updates, last: &'a Last) -> Option<&'a Status> {
    match last {
        Last::Known(status) => {
            let is_old = words::is_told_once(status.outcome) && updates.was_seen(status);
            (!is_old).then_some(status)
        }
        Last::Never | Last::Unreadable(_) => None,
    }
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let (app, updates) = (&visit.app, updates(&visit.app));
    let last = updates.last();
    let phase = updates.phase(&last);
    let found = match phase {
        Phase::Running => Found::default(),
        _ => look(app).await,
    };
    let news = news(&updates, &last);
    let shown = show_ok(&UpdatePage {
        frame: Frame {
            root: visit.root(),
            title: "Server Update",
            icon: ICON,
        },
        version: app.version,
        release: found.release.as_ref(),
        checked: Utc::now(),
        banner: banner(phase, &last, news),
        state: State::of(phase, &found, app.version),
    });
    if let Some(status) = news.filter(|_| phase == Phase::Idle && shown.is_ok()) {
        updates.mark_seen(status);
    }
    shown
}

async fn status(visit: Visit, _admin: Admin) -> Shown {
    let updates = updates(&visit.app);
    let last = updates.last();
    let result = match &last {
        Last::Never => None,
        Last::Known(status) => Some(status.outcome.name()),
        Last::Unreadable(_) => Some("corrupt"),
    };
    let is_running = updates.phase(&last) == Phase::Running;
    let told = value!({"running": is_running, "result": result});
    Ok(json(StatusCode::OK, &told)?)
}

fn conflict(why: impl Into<String>) -> Stop {
    ApiError::Explained(StatusCode::CONFLICT, why.into()).into()
}

/// The page may be old: everything is looked at again. An update that was cut off is ended
/// whatever the forges say, because the updater does that first.
async fn check(app: &App, phase: Phase) -> Result<String, Stop> {
    match phase {
        Phase::Running => Err(conflict("An update is already in progress.")),
        Phase::Stopped => Ok("the rest of the last update".to_owned()),
        Phase::Idle | Phase::Unheard => {
            let found = look(app).await;
            if let Some(why) = found.blocked {
                return Err(conflict(why));
            }
            let offered = found.offered(app.version).map(Release::version);
            let offered = offered.ok_or_else(|| conflict("Already up to date."))?;
            Ok(offered.to_owned())
        }
    }
}

async fn start(visit: Visit, admin: Admin) -> Shown {
    let updates = updates(&visit.app);
    let what = check(&visit.app, updates.phase(&updates.last())).await?;
    if let Err(error) = updates.ask() {
        tracing::error!("the update can't be asked for: {error}");
        let why = "Couldn't start the update; see the server log.";
        return Err(ApiError::Refused(StatusCode::INTERNAL_SERVER_ERROR, why).into());
    }
    let who = &admin.username;
    tracing::warn!("admin={who} asked for a server update to {what}");
    Ok(json(StatusCode::ACCEPTED, &value!({"log_path": LOG}))?)
}

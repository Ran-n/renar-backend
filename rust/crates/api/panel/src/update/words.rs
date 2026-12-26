/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:38:30.568359
+ Revised: 	2026/12/26 03:14:41.231305
*/

//! What the page of server updates says.

use chrono::TimeDelta;
use renar_outside_forges::Release;
use renar_platform_updates::{KEPT_DAYS, Last, Outcome, Phase, Status};

use super::Found;

/// Whether the last update is only news. Otherwise it is told until the next one, because somebody
/// has to look at the server, or may want what the new version left in the database.
pub const fn is_told_once(status: &Status) -> bool {
    match status.outcome {
        Outcome::Ok | Outcome::Current | Outcome::Refused | Outcome::RolledBack => {
            status.kept.is_none()
        }
        Outcome::Running | Outcome::Failed => false,
    }
}

/// How the last update ended: a sentence with the step that failed in the middle, if one did.
pub struct Banner<'a> {
    pub colour: &'static str,
    pub before: String,
    pub step: &'a str,
    pub after: String,
    pub has_log: bool,
}

impl Banner<'_> {
    fn plain(colour: &'static str, text: impl Into<String>) -> Self {
        Self {
            colour,
            before: text.into(),
            step: "",
            after: String::new(),
            has_log: colour != "banner-ok" && colour != "banner-info",
        }
    }
}

/// The banner of an update that ended.
fn ended(status: &Status) -> Banner<'_> {
    let (from, to) = (&status.from_version, &status.to_version);
    let step = status.failed_step.as_deref().unwrap_or("?");
    let why = status.error.as_deref().unwrap_or("?");
    let kept = status.kept.as_ref().map_or_else(String::new, |name| {
        let ended = status.finished_at.unwrap_or(status.started_at);
        let until = (ended + TimeDelta::days(KEPT_DAYS)).format("%Y-%m-%d");
        format!(
            " What {to} left in the database is kept in backups/{name} for {KEPT_DAYS} days, \
             until {until}."
        )
    });
    match status.outcome {
        Outcome::Ok => Banner::plain("banner-ok", format!("Updated {from} \u{2192} {to}.")),
        Outcome::Current => Banner::plain(
            "banner-info",
            format!("Nothing newer to install than {from}."),
        ),
        Outcome::Refused => {
            let text = format!("The update wasn't installed, and nothing was changed: {why}.");
            Banner::plain("banner-warn", text)
        }
        Outcome::RolledBack => Banner {
            before: "Update failed at ".to_owned(),
            step,
            after: format!("; rolled back to {from}.{kept}"),
            ..Banner::plain("banner-warn", "")
        },
        Outcome::Failed | Outcome::Running => Banner {
            before: "Update failed and the rollback failed too (at ".to_owned(),
            step,
            after: format!("); check the server.{kept}"),
            ..Banner::plain("banner-bad", "")
        },
    }
}

/// The banner of the page, if there is something to say.
pub fn banner<'a>(phase: Phase, last: &Last, news: Option<&'a Status>) -> Option<Banner<'a>> {
    let bad = |text| Some(Banner::plain("banner-bad", text));
    match (phase, last) {
        (Phase::Running, _) => None,
        (Phase::Unheard, _) => bad(
            "An update was asked for and the updater didn't start; `journalctl -u renar-update \
             -u renar-update.path` on the server says why.",
        ),
        (Phase::Stopped, _) => bad("The last update stopped without finishing."),
        (Phase::Idle, Last::Unreadable(_)) => bad("The last update's result file is unreadable."),
        (Phase::Idle, _) => news.map(ended),
    }
}

/// The card of the page.
pub struct State<'a> {
    pub pill: &'static str,
    pub colour: &'static str,
    /// Why nothing can be installed; empty when something can, or needn't be.
    pub reason: &'a str,
    /// The release the button installs.
    pub offered: Option<&'a Release>,
    pub button: String,
    pub may_start: bool,
    pub is_running: bool,
    pub is_retryable: bool,
}

impl<'a> State<'a> {
    fn plain(pill: &'static str, colour: &'static str) -> Self {
        Self {
            pill,
            colour,
            reason: "",
            offered: None,
            button: "Update".to_owned(),
            may_start: false,
            is_running: false,
            is_retryable: false,
        }
    }

    pub(super) fn of(phase: Phase, found: &'a Found, running: &str) -> Self {
        if phase == Phase::Running {
            return Self {
                is_running: true,
                ..Self::plain("Updating", "pill-new")
            };
        }
        let state = Self::found(found, running);
        if phase != Phase::Stopped {
            return state;
        }
        Self {
            button: "Finish the last update".to_owned(),
            may_start: true,
            ..state
        }
    }

    fn found(found: &'a Found, running: &str) -> Self {
        if let Some(reason) = &found.blocked {
            return Self {
                reason,
                is_retryable: found.is_retryable,
                ..Self::plain("Blocked", "pill-blocked")
            };
        }
        let Some(release) = found.offered(running) else {
            return Self::plain("Up to date", "pill-ok");
        };
        Self {
            offered: Some(release),
            button: format!("Update to {}", release.version()),
            may_start: true,
            ..Self::plain("New release", "pill-new")
        }
    }
}

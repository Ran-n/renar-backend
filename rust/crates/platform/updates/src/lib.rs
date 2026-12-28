/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:29:27.128865
+ Revised: 	2026/12/28 15:01:08.038540
*/

//! The folder through which the server and its updater speak. They are two programs with different
//! rights: the server answers the internet and can change nothing of itself, and the updater
//! answers nobody and can.
//!
//! ```text
//! /var/lib/renar-update/     the updater's; the server only reads
//! ├── asked/                 the server's; the updater never opens anything in it
//! │   ├── now                written when someone presses Update: that it changed is all it says
//! │   └── seen               which outcome the panel has shown already
//! ├── status.json            how the last update goes, or went
//! ├── lock, journal.json     the updater's own
//! └── backups/               the database before each update; only the updater may read them
//! ```

mod replace;
mod status;

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub use replace::{Readers, create_private, make_folder, put_in_place, replace};
pub use status::{Last, Outcome, Status};

/// How often the updater shows that it is alive while it works.
pub const BEAT: Duration = Duration::from_secs(10);
/// How long a dump is kept, in days. `renar-update.conf` has systemd delete the older ones.
pub const KEPT_DAYS: i64 = 14;
/// How long after its last sign the updater counts as dead.
const SILENCE: Duration = Duration::from_mins(1);
/// How long the service manager may take to start the updater.
const PATIENCE: Duration = Duration::from_mins(1);

/// What is going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Nothing.
    Idle,
    /// An update was asked for or is under way.
    Running,
    /// One was asked for, and no updater came.
    Unheard,
    /// The updater ended in the middle of one.
    Stopped,
}

/// The folder.
#[derive(Debug, Clone)]
pub struct Updates(PathBuf);

impl Updates {
    /// The folder at this place, which may not be there: then this server has no updater.
    #[must_use]
    pub const fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// Where it is.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.0
    }

    /// Where the updater says how it goes.
    #[must_use]
    pub fn status_file(&self) -> PathBuf {
        self.0.join("status.json")
    }

    fn asked(&self, name: &str) -> PathBuf {
        self.0.join("asked").join(name)
    }

    /// Whether the server was installed with an updater.
    #[must_use]
    pub fn are_installed(&self) -> bool {
        self.0.join("asked").is_dir()
    }

    /// Asks for an update. What is written is for people: the updater goes by the change alone,
    /// so whoever breaks into the server can say nothing else to it.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn ask(&self) -> io::Result<()> {
        let now = chrono::Utc::now().to_rfc3339();
        std::fs::write(self.asked("now"), format!("asked at {now}\n"))
    }

    /// How the last update went.
    #[must_use]
    pub fn last(&self) -> Last {
        status::read(&self.status_file())
    }

    /// What is going on, by the last status.
    #[must_use]
    pub fn phase(&self, last: &Last) -> Phase {
        let status = match last {
            Last::Known(status) => Some(status),
            Last::Never | Last::Unreadable(_) => None,
        };
        let is_open = status.is_some_and(|status| status.outcome == Outcome::Running);
        let sign = if is_open {
            changed(&self.status_file())
        } else {
            // An update that was cut off keeps its start when it is finished later, on request.
            status.map(|status| status.finished_at.unwrap_or(status.started_at).into())
        };
        let since = |moment: SystemTime| moment.elapsed().unwrap_or_default();
        let is_alive = is_open && sign.is_some_and(|sign| since(sign) <= SILENCE);
        let asked = changed(&self.asked("now"));
        let asked = asked.filter(|asked| sign.is_none_or(|sign| *asked > sign));
        match asked {
            _ if is_alive => Phase::Running,
            Some(asked) if since(asked) <= PATIENCE => Phase::Running,
            _ if is_open => Phase::Stopped,
            Some(_) => Phase::Unheard,
            None => Phase::Idle,
        }
    }

    /// Whether the panel has shown this outcome.
    #[must_use]
    pub fn was_seen(&self, status: &Status) -> bool {
        let seen = std::fs::read_to_string(self.asked("seen"));
        seen.is_ok_and(|seen| seen == status.started_at.to_rfc3339())
    }

    /// Remembers that the panel has shown this outcome.
    pub fn mark_seen(&self, status: &Status) {
        let seen = status.started_at.to_rfc3339();
        if let Err(error) = std::fs::write(self.asked("seen"), seen) {
            tracing::error!("the update's outcome will be shown again: {error}");
        }
    }
}

fn changed(file: &Path) -> Option<SystemTime> {
    let about = std::fs::symlink_metadata(file).ok()?;
    about.modified().ok()
}

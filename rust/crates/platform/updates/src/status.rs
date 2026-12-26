/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:29:27.236939
+ Revised: 	2026/12/26 01:58:45.558501
*/

//! How an update goes, as the updater writes it and the panel reads it.

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{Readers, replace};

/// How an update ended, if it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It is under way.
    Running,
    /// The new version runs.
    Ok,
    /// There was nothing newer.
    Current,
    /// The release can't be installed, and nothing was changed.
    Refused,
    /// It failed, and the version from before runs again.
    RolledBack,
    /// It failed, and so did going back.
    Failed,
}

impl Outcome {
    /// Its name in the file and in the panel's answers.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Ok => "ok",
            Self::Current => "current",
            Self::Refused => "refused",
            Self::RolledBack => "rolled_back",
            Self::Failed => "failed",
        }
    }
}

/// An update. Everyone on the computer may read it, so no text in it quotes the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// How it goes, or went.
    #[serde(rename = "status")]
    pub outcome: Outcome,
    /// When it began.
    pub started_at: DateTime<Utc>,
    /// When it ended.
    pub finished_at: Option<DateTime<Utc>>,
    /// The version before it.
    pub from_version: String,
    /// The version it brings; empty until that is known.
    pub to_version: String,
    /// The step that failed.
    pub failed_step: Option<String>,
    /// Why.
    pub error: Option<String>,
    /// The dump with what the new version left in the database, when that was put back.
    #[serde(default)]
    pub kept: Option<String>,
}

/// The last update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Last {
    /// There was none.
    Never,
    /// This one.
    Known(Status),
    /// Its file can't be read, for this reason.
    Unreadable(String),
}

pub fn read(file: &Path) -> Last {
    let text = match std::fs::read(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Last::Never,
        Err(error) => return Last::Unreadable(error.to_string()),
    };
    serde_json::from_slice(&text)
        .map_or_else(|error| Last::Unreadable(error.to_string()), Last::Known)
}

impl Status {
    /// One that begins now.
    #[must_use]
    pub fn begun(from_version: &str) -> Self {
        Self {
            outcome: Outcome::Running,
            started_at: Utc::now(),
            finished_at: None,
            from_version: from_version.to_owned(),
            to_version: String::new(),
            failed_step: None,
            error: None,
            kept: None,
        }
    }

    /// Writes it down, for the panel to read.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        replace(file, &text, Readers::Everyone)
    }

    /// Shows that the updater is alive.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn beat(file: &Path) -> io::Result<()> {
        let opened = File::options().write(true).open(file)?;
        opened.set_modified(SystemTime::now())
    }
}

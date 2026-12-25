/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.073257
+ Revised: 	2026/12/26 00:47:28.276247
*/

//! What an update that is under way needs to know of its beginning. While this file is there, the
//! server may be stopped or half replaced; whoever runs the updater next finishes or undoes it.
//!
//! It says how things were and how they shall be, not which step came last: what was done is seen
//! on the disk and in the database themselves.

use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, Utc};
use renar_platform_updates::{Readers, replace};
use serde::{Deserialize, Serialize};

/// See the module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    /// When the update began.
    pub started_at: DateTime<Utc>,
    /// The version before it.
    pub from_version: String,
    /// The version it brings.
    pub to_version: String,
    /// The BLAKE3 hash of the program before it.
    pub from_program: String,
    /// The hash of the one it brings.
    pub to_program: String,
    /// The database's revision before it.
    pub from_revision: String,
    /// The revision the new program needs.
    pub to_revision: String,
    /// The file in `backups` with the database as it was when the server had stopped. Only there
    /// when the revisions differ, and once it is whole.
    pub dump: Option<String>,
}

impl Journal {
    /// Whether the database has to change.
    #[must_use]
    pub fn migrates(&self) -> bool {
        self.from_revision != self.to_revision
    }

    /// The one that is there, if any.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn read(file: &Path) -> io::Result<Option<Self>> {
        match fs::read(file) {
            Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes it down.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        replace(file, &serde_json::to_vec_pretty(self)?, Readers::Owner)
    }
}

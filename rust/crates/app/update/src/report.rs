/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.249123
+ Revised: 	2026/12/26 01:58:45.124375
*/

//! Saying how the update goes, for the panel and for the log.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;

use chrono::Utc;
use renar_platform_updates::{BEAT, Outcome, Status};

use crate::machine::Trouble;

/// A step that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// Its name.
    pub step: &'static str,
    /// Why.
    pub why: Trouble,
}

/// Gives the errors of a step its name.
pub trait At<T> {
    /// See the trait.
    fn at(self, step: &'static str) -> Result<T, Failed>;
}

impl<T, E: std::fmt::Display> At<T> for Result<T, E> {
    fn at(self, step: &'static str) -> Result<T, Failed> {
        self.map_err(|error| Failed {
            step,
            why: Trouble::of(error),
        })
    }
}

fn beat(file: &Path) {
    if let Err(error) = Status::beat(file) {
        tracing::warn!("the panel may think that the update stopped: {error}");
    }
}

/// Shows every few seconds that the updater is alive, until it is let go of.
struct Pulse {
    stop: Option<Sender<()>>,
    beating: Option<JoinHandle<()>>,
}

impl Pulse {
    fn start(file: PathBuf) -> Self {
        let (stop, stopped) = channel::<()>();
        let beating = std::thread::spawn(move || {
            while stopped.recv_timeout(BEAT) == Err(RecvTimeoutError::Timeout) {
                beat(&file);
            }
        });
        Self {
            stop: Some(stop),
            beating: Some(beating),
        }
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(beating) = self.beating.take() {
            drop(beating.join());
        }
    }
}

/// The status of the update under way.
pub struct Report {
    status: Status,
    file: PathBuf,
    pulse: Pulse,
}

impl Report {
    /// Says that an update is under way.
    pub fn begin(status: Status, file: PathBuf) -> io::Result<Self> {
        status.write(&file)?;
        let pulse = Pulse::start(file.clone());
        Ok(Self {
            status,
            file,
            pulse,
        })
    }

    /// Says which version it brings.
    pub fn brings(&mut self, version: &str) {
        version.clone_into(&mut self.status.to_version);
        self.write();
    }

    /// Says which dump has what the new version left in the database.
    pub fn kept(&mut self, name: Option<String>) {
        self.status.kept = name;
    }

    fn write(&self) {
        if let Err(error) = self.status.write(&self.file) {
            tracing::error!("the update's status can't be written: {error}");
        }
    }

    /// Says how it ended.
    pub fn end(mut self, outcome: Outcome, failed: Option<Failed>) -> Status {
        drop(self.pulse);
        self.status.outcome = outcome;
        self.status.finished_at = Some(Utc::now());
        if let Some(Failed { step, why }) = failed {
            self.status.failed_step = Some(step.to_owned());
            self.status.error = Some(why.to_string());
        }
        // Not `write`: the pulse is gone from `self`.
        if let Err(error) = self.status.write(&self.file) {
            tracing::error!("the update's outcome can't be written: {error}");
        }
        self.status
    }
}

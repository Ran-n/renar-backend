/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.015424
+ Revised: 	2026/12/26 01:58:44.685660
*/

//! The order of an update.
//!
//! 1. While the server runs: find the newest release, download its program and check it, ask it
//!    what it needs, look at the room on the disk and at the database. Whatever is wrong until
//!    here only means that nothing happens.
//! 2. Write the [`Journal`]. From here on, whoever finds it knows what to put back.
//! 3. Stop the server. When the database has to change: dump it, now that nobody writes any more,
//!    and have the new program change it, in one transaction.
//! 4. Put the new program in the place of the old, which is one step for the disk.
//! 5. Start it and wait until it says its version. Then the journal goes.
//!
//! Going back first keeps what the new version left in the database, and stops when it can't. It
//! looks at what is there instead of at what was done: it restores the dump if the
//! database isn't at its old revision, puts the old program back if another is installed, and
//! starts it. So it may itself be cut off anywhere and begun again.

mod back;
mod install;
mod prepare;

use renar_outside_forges::{Forges, Keys, NoRelease, Release};
use renar_platform_updates::{Outcome, Status};

use crate::journal::Journal;
use crate::machine::Machine;
use crate::places::{NotBegun, Places, remove};
use crate::postgres::Postgres;
use crate::report::{Failed, Report};

/// See the module.
pub struct Updater<M> {
    /// The version of the installed program.
    pub running: &'static str,
    /// Where everything is.
    pub places: Places,
    /// The server's database.
    pub postgres: Postgres,
    /// The rest of the computer.
    pub machine: M,
    /// Where programs are downloaded.
    pub forges: Forges,
    /// Who may sign them.
    pub keys: Keys,
}

impl<M: Machine> Updater<M> {
    /// Installs the newest release, which `newest` finds. When an earlier update was cut off, that
    /// one is finished or undone instead.
    ///
    /// # Errors
    ///
    /// [`NotBegun`], when it did nothing and wrote no status. Any other failure is in the status.
    pub async fn update(
        &self,
        newest: impl Future<Output = Result<Release, NoRelease>>,
    ) -> Result<Status, NotBegun> {
        let _lock = self.places.lock()?;
        if let Some(journal) = self.places.unfinished()? {
            return self.finish(&journal).await;
        }
        let mut report = self.report(Status::begun(self.running))?;
        self.places.drop_new();
        let ready = match self.prepare(newest, &mut report).await {
            Ok(Some(ready)) => ready,
            Ok(None) => return Ok(report.end(Outcome::Current, None)),
            Err(failed) => {
                self.places.drop_new();
                tracing::error!("nothing was changed: {}: {}", failed.step, failed.why);
                return Ok(report.end(Outcome::Refused, Some(failed)));
            }
        };
        let mut journal = ready;
        Ok(match self.install(&mut journal).await {
            Ok(()) => self.done(report),
            Err(failed) => self.go_back((report, &journal), failed).await,
        })
    }

    /// Finishes or undoes an update that was cut off. None when there is none.
    ///
    /// # Errors
    ///
    /// As [`Updater::update`].
    pub async fn recover(&self) -> Result<Option<Status>, NotBegun> {
        let _lock = self.places.lock()?;
        match self.places.unfinished()? {
            Some(journal) => self.finish(&journal).await.map(Some),
            None => Ok(None),
        }
    }

    fn report(&self, status: Status) -> Result<Report, NotBegun> {
        let file = self.places.updates.status_file();
        Report::begin(status, file.clone()).map_err(|error| NotBegun::Disk(file, error))
    }

    /// The journal goes last: until then, whoever comes next looks at everything again.
    fn done(&self, report: Report) -> Status {
        let status = report.end(Outcome::Ok, None);
        remove(&self.places.journal());
        let (from, to) = (&status.from_version, &status.to_version);
        tracing::info!("updated from {from} to {to}");
        status
    }

    async fn go_back(&self, (report, journal): (Report, &Journal), failed: Failed) -> Status {
        let mut report = report;
        let Failed { step, why } = &failed;
        let from = &journal.from_version;
        tracing::error!("the update failed at {step} ({why}): going back to {from}");
        let undone = self.undo(journal).await;
        report.kept(self.kept(journal));
        match undone {
            Ok(()) => {
                let status = report.end(Outcome::RolledBack, Some(failed));
                remove(&self.places.journal());
                self.places.drop_new();
                tracing::warn!("{from} runs again");
                status
            }
            Err(again) => {
                tracing::error!("going back failed at {}: {}", again.step, again.why);
                let why = format!("{why}; going back failed at {}: {}", again.step, again.why);
                let why = crate::machine::Trouble(why);
                report.end(Outcome::Failed, Some(Failed { step, why }))
            }
        }
    }
}

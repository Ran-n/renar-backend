/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:34.923664
+ Revised: 	2026/12/26 00:47:28.131444
*/

//! Going back, and finishing what was cut off.

use renar_platform_updates::{Outcome, Status};

use super::Updater;
use crate::journal::Journal;
use crate::machine::{Machine, Trouble};
use crate::places::{NotBegun, hash};
use crate::report::{At, Failed};

/// What is installed and in the database at the moment.
struct Now {
    program: String,
    revision: Option<String>,
}

impl Now {
    fn is_before(&self, journal: &Journal) -> bool {
        self.program == journal.from_program && self.is_unchanged(journal)
    }

    fn is_after(&self, journal: &Journal) -> bool {
        let revision = self.revision.as_deref();
        self.program == journal.to_program && revision == Some(&journal.to_revision)
    }

    /// Whether the database is as it was.
    fn is_unchanged(&self, journal: &Journal) -> bool {
        self.revision.as_deref() == Some(&journal.from_revision)
    }
}

impl<M: Machine> Updater<M> {
    async fn now(&self) -> Result<Now, Failed> {
        // Waits for a migration whose program was killed, until the database has undone it.
        let revision = self.postgres.database.settled_revision().await;
        Ok(Now {
            program: hash(&self.places.program).at("look")?,
            revision: revision.at("look")?,
        })
    }

    /// Finishes an update that was cut off when only the check was missing, and undoes any other.
    /// The new version may have served people since, as after a power cut, so it isn't thrown away
    /// while it works.
    pub(super) async fn finish(&self, journal: &Journal) -> Result<Status, NotBegun> {
        tracing::warn!("the update to {} was cut off", journal.to_version);
        let status = Status {
            started_at: journal.started_at,
            to_version: journal.to_version.clone(),
            ..Status::begun(&journal.from_version)
        };
        let report = self.report(status)?;
        let failed = match self.now().await {
            Ok(now) if now.is_after(journal) => match self.try_new(journal).await {
                Ok(()) => return Ok(self.done(report)),
                Err(failed) => failed,
            },
            Ok(_) => Failed {
                step: "interrupted",
                why: Trouble("the update was cut off".to_owned()),
            },
            Err(failed) => return Ok(report.end(Outcome::Failed, Some(failed))),
        };
        Ok(self.go_back((report, journal), failed).await)
    }

    async fn try_new(&self, journal: &Journal) -> Result<(), Failed> {
        self.machine.start().await.at("start")?;
        self.machine.answers(&journal.to_version).await.at("verify")
    }

    /// Puts the program and the database from before back, whichever of them isn't there.
    pub(super) async fn undo(&self, journal: &Journal) -> Result<(), Failed> {
        let now = self.now().await?;
        if ![&journal.from_program, &journal.to_program].contains(&&now.program) {
            let why = "somebody else replaced the program meanwhile; delete journal.json when all \
                is well";
            let why = Trouble(why.to_owned());
            return Err(Failed { step: "look", why });
        }
        if !now.is_before(journal) {
            self.machine.stop().await.at("stop")?;
        }
        if !now.is_unchanged(journal) {
            self.restore(journal).await?;
        }
        if now.program != journal.from_program {
            self.put_old_back(journal)?;
        }
        self.machine.start().await.at("start")?;
        self.machine
            .answers(&journal.from_version)
            .await
            .at("verify")
    }

    async fn restore(&self, journal: &Journal) -> Result<(), Failed> {
        let Some(name) = &journal.dump else {
            let why = "the database changed, and there is no dump of this update";
            let why = Trouble(why.to_owned());
            return Err(Failed {
                step: "restore",
                why,
            });
        };
        let file = self.places.backups().join(name);
        // Somebody may have written something between the new version's start and its end. It
        // can't stay, but it isn't lost.
        let since = file.with_added_extension("after");
        if let Err(why) = self.postgres.dump(&since).await {
            tracing::warn!("what was written since the update can't be kept: {why}");
        }
        tracing::warn!("restoring the database from {name}");
        self.postgres.restore(&file).await.at("restore")?;
        let revision = self.postgres.database.settled_revision().await;
        let revision = revision.at("restore")?;
        if revision.as_deref() == Some(&journal.from_revision) {
            return Ok(());
        }
        let why = Trouble("the dump holds another revision".to_owned());
        Err(Failed {
            step: "restore",
            why,
        })
    }

    fn put_old_back(&self, journal: &Journal) -> Result<(), Failed> {
        let kept = hash(&self.places.old_program()).at("swap back")?;
        if kept != journal.from_program {
            let why = Trouble("the copy of the old program isn't the old program".to_owned());
            let step = "swap back";
            return Err(Failed { step, why });
        }
        self.places.put_old_back().at("swap back")
    }
}

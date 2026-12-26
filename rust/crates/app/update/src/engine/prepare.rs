/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:34.985893
+ Revised: 	2026/12/26 01:58:44.816861
*/

//! Everything that can go wrong without the server noticing.

use renar_outside_forges::{NoRelease, Program, Release};

use super::Updater;
use crate::journal::Journal;
use crate::machine::{Machine, Needs, Trouble};
use crate::places::{hash, let_run};
use crate::report::{At, Failed, Report};

/// Room to spare, beside what is counted.
const SPARE: u64 = 64_000_000;
/// How often the database must fit on the disk when it has to change: its dump, the one of what was
/// written since, the script that puts it back, and what `PostgreSQL` holds twice meanwhile.
const DATABASES: u64 = 4;

fn refused<T>(step: &'static str, why: impl Into<String>) -> Result<T, Failed> {
    let why = Trouble(why.into());
    Err(Failed { step, why })
}

impl<M: Machine> Updater<M> {
    /// Gets everything ready, up to the journal. None when there is nothing newer.
    pub(super) async fn prepare(
        &self,
        newest: impl Future<Output = Result<Release, NoRelease>>,
        report: &mut Report,
    ) -> Result<Option<Journal>, Failed> {
        let Some(program) = self.newer(newest.await)? else {
            return Ok(None);
        };
        report.brings(&program.version);
        self.machine.is_found(self.running).await.at("server")?;
        let installed = std::fs::metadata(&self.places.program).at("space")?.len();
        // The new program and a copy of the old one.
        self.need_room(self.places.program_folder(), installed * 2)?;
        let to_program = self.download(&program).await?;
        let needs = self.machine.needs(&self.places.new_program()).await;
        let needs = needs.at("program")?;
        if needs.version != program.version {
            let (says, is) = (&needs.version, &program.version);
            return refused("program", format!("release {is} holds version {says}"));
        }
        let from_revision = self.look_at_database(&needs).await?;
        let journal = Journal {
            started_at: chrono::Utc::now(),
            from_version: self.running.to_owned(),
            to_version: program.version,
            from_program: hash(&self.places.program).at("program")?,
            to_program,
            from_revision,
            to_revision: needs.revision,
            dump: None,
        };
        self.places.keep_old().at("space")?;
        if !journal.migrates() {
            // Never needed to go back, so it may be made while the server runs.
            let file = self.places.backups().join(dump_name(&journal));
            self.postgres.dump(&file).await.at("backup")?;
        }
        journal.write(&self.places.journal()).at("space")?;
        Ok(Some(journal))
    }

    /// The program of the newest release, if it is newer than the installed one. An older one is
    /// never installed, however well it is signed: it may have a hole that is known by now.
    fn newer(&self, newest: Result<Release, NoRelease>) -> Result<Option<Program>, Failed> {
        let newest = newest.at("check")?;
        match newest.is_newer_than(self.running) {
            Some(true) => newest.program().map(Some).at("check"),
            Some(false) => Ok(None),
            None => {
                let (tag, running) = (&newest.tag, self.running);
                refused("check", format!("{tag:?} can't be compared with {running}"))
            }
        }
    }

    async fn download(&self, program: &Program) -> Result<String, Failed> {
        let (version, to) = (&program.version, self.places.new_program());
        tracing::info!("downloading {version}");
        let hash = self.forges.fetch(program, &self.keys, &to).await;
        let hash = hash.at("download")?;
        let_run(&to).at("download")?;
        tracing::info!("{version} is signed with the release key, BLAKE3 {hash}");
        Ok(hash)
    }

    fn need_room(&self, folder: &std::path::Path, bytes: u64) -> Result<(), Failed> {
        let free = self.machine.free_space(folder).at("space")?;
        let needed = bytes.saturating_add(SPARE);
        if free >= needed {
            return Ok(());
        }
        let mebibytes = |bytes: u64| bytes.div_ceil(1024 * 1024);
        let (needed, free) = (mebibytes(needed), mebibytes(free));
        let folder = folder.display();
        refused(
            "space",
            format!("{folder} needs {needed} MB free and has {free}"),
        )
    }

    /// Makes sure that the new program can work with the database, and gives its revision.
    async fn look_at_database(&self, needs: &Needs) -> Result<String, Failed> {
        let database = &self.postgres.database;
        let revision = database
            .settled_revision(self.postgres.patience)
            .await
            .at("database")?;
        let revision = revision.filter(|revision| needs.from.contains(revision));
        let Some(revision) = revision else {
            return refused("database", "the new version doesn't know its revision");
        };
        let size = database.size().await.at("database")?;
        let is_changed = revision != needs.revision;
        let times = if is_changed { DATABASES } else { 1 };
        self.need_room(&self.places.backups(), size.saturating_mul(times))?;
        if is_changed {
            database.check_ownership().await.at("database")?;
            let beside = self.places.backups().join("renar");
            let rehearsed = self.postgres.rehearse(&beside, &self.places.list()).await;
            rehearsed.at("backup")?;
        }
        Ok(revision)
    }
}

/// The name of the dump of the database as an update found it.
pub(super) fn dump_name(journal: &Journal) -> String {
    let at = journal.started_at.format("%Y%m%d-%H%M%S");
    format!("renar-{}-{at}.dump", journal.from_version)
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:34.954178
+ Revised: 	2026/12/26 01:58:44.770387
*/

//! The part of an update during which the server is away.

use super::Updater;
use super::prepare::dump_name;
use crate::journal::Journal;
use crate::machine::Machine;
use crate::report::{At, Failed};

impl<M: Machine> Updater<M> {
    /// Does what [`super`] says from step 3 on. Whatever fails here has to be undone.
    pub(super) async fn install(&self, journal: &mut Journal) -> Result<(), Failed> {
        self.machine.stop().await.at("stop")?;
        if journal.migrates() {
            self.migrate(journal).await?;
        }
        self.places.put_new_in().at("swap")?;
        self.machine.start().await.at("start")?;
        self.machine.answers(&journal.to_version).await.at("verify")
    }

    async fn migrate(&self, journal: &mut Journal) -> Result<(), Failed> {
        // A session the server left behind would keep the dump and the change waiting.
        let ended = self.postgres.database.end_leftovers().await;
        ended.at("backup")?;
        let name = dump_name(journal);
        let file = self.places.backups().join(&name);
        self.postgres.dump(&file).await.at("backup")?;
        journal.dump = Some(name);
        journal.write(&self.places.journal()).at("backup")?;
        let (from, to) = (&journal.from_revision, &journal.to_revision);
        tracing::info!("bringing the database from {from} to {to}");
        let new_program = self.places.new_program();
        self.machine.migrate(&new_program).await.at("migrate")
    }
}

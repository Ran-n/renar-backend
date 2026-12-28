/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.935756
+ Revised: 	2026/12/28 04:21:22.377755
*/

//! What an import tells of itself while it runs: to its owner, and to a server started since.

use std::sync::Arc;

use renar_api_shared::App;
use renar_platform_database::Failure;
use renar_platform_database::transfers::ImportJob;
use serde_json::Value;

use super::{Imports, Source};
use crate::refusal::Refusal;

/// Tells how far one import is.
#[derive(Clone)]
pub struct Reporter {
    app: App,
    imports: Arc<Imports>,
    /// Whose import it is.
    pub user: i32,
    source: Source,
}

impl Reporter {
    /// Begins an import: from here on its owner sees it as running, until [`Reporter::end`].
    pub fn begin(app: &App, (user, source): (i32, Source)) -> Self {
        let imports = app.memory::<Imports>();
        imports.begin(user, source);
        Self {
            app: app.clone(),
            imports,
            user,
            source,
        }
    }

    /// Writes down that it began, for a server started since.
    pub async fn save_start(&self) {
        self.save((false, None), None).await;
    }

    /// Begins a stage of so many rows.
    pub fn stage(&self, stage: &'static str, total: usize) {
        self.imports.change((self.user, self.source), |progress| {
            (progress.stage, progress.done, progress.total) = (stage, 0, total);
        });
    }

    /// So many rows of the stage are done.
    pub fn done(&self, done: usize) {
        let of = (self.user, self.source);
        self.imports.change(of, |progress| progress.done = done);
    }

    /// Ends the import, with what it did until then.
    pub async fn end(&self, ended: Result<(), Refusal>, summary: Value) {
        let (user, label) = (self.user, self.source.label());
        let error = match &ended {
            Ok(()) => None,
            Err(Refusal::Own(error)) => {
                tracing::error!("{label} import failed for user_id={user}: {error:?}");
                ended.as_ref().err().map(Refusal::outcome)
            }
            Err(refusal) => {
                let told = refusal.outcome();
                tracing::warn!("{label} import refused for user_id={user}: {told}");
                Some(told)
            }
        };
        self.imports.change((user, self.source), |progress| {
            if error.is_some() {
                (progress.stage, progress.done, progress.total) = ("Failed", 0, 0);
            } else {
                progress.stage = "Done";
            }
            progress.finished = true;
            progress.error = error;
            progress.summary = Some(summary.clone());
        });
        self.save((true, error), Some(summary)).await;
    }

    /// Writes down how the import stands. It goes on if that fails: only a server started since
    /// would ask.
    async fn save(&self, (finished, error): (bool, Option<&str>), summary: Option<Value>) {
        let job = ImportJob {
            kind: self.source.kind().to_owned(),
            finished,
            error: error.map(str::to_owned),
            summary,
        };
        if let Err(failure) = self.saved(&job).await {
            let (kind, user) = (&job.kind, self.user);
            tracing::warn!("the state of the {kind} import of user_id={user} is lost: {failure}");
        }
    }

    async fn saved(&self, job: &ImportJob) -> Result<(), Failure> {
        let mut work = self.app.database.begin().await?;
        work.save_import_job(self.user, job).await?;
        work.commit().await
    }
}

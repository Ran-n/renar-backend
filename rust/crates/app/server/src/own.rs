/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:29:27.313198
+ Revised: 	2026/12/26 00:47:28.776859
*/

//! What the program does for itself instead of serving: its database, and its next version. These
//! have no counterpart among the Python server's commands.

use std::path::Path;

use renar_platform_database::{Database, History};
use renar_platform_logging::start_on_console;
use renar_platform_settings::{Env, Settings};
use renar_server::version;
use serde_json::json;
use tracing::level_filters::LevelFilter;

use crate::units::units;
use crate::update::update;

/// How one ends: with something to say, or with why it did nothing.
pub type Ended = Result<String, String>;

/// One of them.
pub struct Own {
    pub name: &'static str,
    pub about: &'static str,
    pub run: fn(&[String], &Path) -> Ended,
}

pub const OWN: &[Own] = &[
    Own {
        name: "migrate",
        about: "Bring the database up to date (back it up and stop the server first)",
        run: migrate,
    },
    Own {
        name: "schema",
        about: "Say which database this program needs, for the updater",
        run: |_, _| Ok(schema()),
    },
    Own {
        name: "units",
        about: "Install the files that run the server with systemd",
        run: units,
    },
    Own {
        name: "update",
        about: "Install the newest release, or put everything back",
        run: update,
    },
];

/// The updater of another version reads this: names are only ever added.
fn schema() -> String {
    let ours = History::OURS;
    let revisions: Vec<_> = ours.revisions().collect();
    json!({"version": version(), "revision": ours.newest(), "from": revisions}).to_string()
}

/// Does something with the server's settings, on this thread.
pub fn with_settings<F: Future<Output = Ended>>(
    root: &Path,
    work: impl FnOnce(Settings) -> F,
) -> Ended {
    let settings = Settings::read(Env::of_process(), root).map_err(|error| error.to_string())?;
    start_on_console(LevelFilter::INFO).map_err(|error| error.to_string())?;
    let threads = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    threads
        .map_err(|error| error.to_string())?
        .block_on(work(settings))
}

fn migrate(_: &[String], root: &Path) -> Ended {
    with_settings(root, async |settings| {
        let database = Database::new(&settings.database_url, settings.database_limits);
        let database = database.map_err(|error| error.to_string())?;
        let made = database
            .migrate(History::OURS)
            .await
            .map_err(|error| error.to_string())?;
        database.close().await;
        Ok(match made.as_slice() {
            [] => "the database is up to date".to_owned(),
            made => format!("the database is at {} now", made.join(", then ")),
        })
    })
}

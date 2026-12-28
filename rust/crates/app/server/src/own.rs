/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:29:27.313198
+ Revised: 	2026/12/28 06:04:29.551719
*/

//! What the program does for itself instead of serving: its database, and its next version. These
//! have no counterpart among the Python server's commands.

use std::path::Path;

use renar_platform_database::{Database, History};
use renar_platform_logging::start_on_console;
use renar_platform_settings::{Env, Refused, Settings};
use renar_server::version;
use serde_json::json;
use tracing::level_filters::LevelFilter;

use crate::units::units;
use crate::update::update;

const MIGRATE_USAGE: &str = "usage: renar-server migrate\n\n\
    Brings the database in DATABASE_URL up to date. Back it up and stop the server first: there is\n\
    no way back but the backup. `renar-server update` does all of that by itself.";
const SCHEMA_USAGE: &str = "usage: renar-server schema\n\n\
    Says, as JSON, which revision of the database this program needs and from which ones it can\n\
    bring one there. It asks no database. With DATABASE_URL set, it first makes sure that it can\n\
    use the settings, and says which one it can't.";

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
        run: schema,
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

/// How one that takes nothing is called, when that is what was asked. Whatever else it is given is
/// refused: somebody wanted another thing than it does.
fn takes_nothing(given: &[String], usage: &str) -> Result<Option<String>, String> {
    let asks = |word: &String| ["--help", "-h"].contains(&word.as_str());
    if given.iter().any(asks) {
        return Ok(Some(usage.to_owned()));
    }
    given
        .first()
        .map_or(Ok(None), |word| Err(format!("{word}?\n{usage}")))
}

fn schema(given: &[String], root: &Path) -> Ended {
    if let Some(usage) = takes_nothing(given, SCHEMA_USAGE)? {
        return Ok(usage);
    }
    accept_settings(root)?;
    Ok(needed_database())
}

/// Refuses the settings that [`migrate`] would refuse. The updater asks for the schema while the
/// server still runs, with the environment it calls `migrate` in once the server is stopped, so this
/// stops no update that could succeed. Without an address there are no settings to look at: somebody
/// only asks which version this is.
fn accept_settings(root: &Path) -> Result<(), String> {
    let refused = Settings::read(Env::of_process(), root).err();
    let has_address = |refused: &Refused| refused.0.iter().all(|it| it.name != "DATABASE_URL");
    refused
        .filter(has_address)
        .map_or(Ok(()), |refused| Err(refused.to_string()))
}

/// The updater of another version reads this: names are only ever added.
fn needed_database() -> String {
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

fn migrate(given: &[String], root: &Path) -> Ended {
    if let Some(usage) = takes_nothing(given, MIGRATE_USAGE)? {
        return Ok(usage);
    }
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

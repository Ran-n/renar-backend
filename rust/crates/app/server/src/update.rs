/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.502840
+ Revised: 	2026/12/26 00:47:29.134708
*/

//! `renar-server update`: the updater, on the computer it runs on. What it does and why is in
//! `renar-update`.

use std::path::Path;

use renar_outside_forges::{Forges, Keys};
use renar_platform_database::Database;
use renar_platform_settings::Settings;
use renar_platform_updates::{Outcome, Status, Updates};
use renar_server::version;
use renar_update::{Control, Host, PATIENCE, Places, Postgres, Updater};

use crate::own::{Ended, with_settings};

const USAGE: &str = "usage: renar-server update [--recover] [--service NAME | --control PROGRAM] \
    [--port NUMBER]\n\n\
    Installs the newest release, and puts everything back when that fails. An update that was cut\n\
    off is finished or undone first; --recover does only that.\n\n\
    --service  the server's name for systemd (renar-server)\n\
    --control  without systemd: a program that stops or starts the server when it is called with\n\
    \x20          `stop` or `start`, and waits until that is done\n\
    --port     where the server answers on this computer (8000)";

/// What the updater was started for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    /// To install what is newest.
    Newest,
    /// To end what was cut off, if anything was.
    Rest,
    /// To say how it is called.
    Help,
}

#[derive(Debug)]
struct Wanted {
    task: Task,
    host: Host,
}

fn read(given: &[String]) -> Result<Wanted, String> {
    let mut wanted = Wanted {
        task: Task::Newest,
        host: Host {
            control: Control::Service("renar-server".to_owned()),
            port: 8000,
            patience: PATIENCE,
        },
    };
    let mut given = given.iter();
    while let Some(name) = given.next() {
        match name.as_str() {
            "--recover" => {
                wanted.task = Task::Rest;
                continue;
            }
            "--help" | "-h" => {
                wanted.task = Task::Help;
                return Ok(wanted);
            }
            _ => {}
        }
        let value = given.next().ok_or_else(|| format!("{name}?\n{USAGE}"))?;
        match name.as_str() {
            "--service" => wanted.host.control = Control::Service(value.clone()),
            "--control" => wanted.host.control = Control::Program(value.into()),
            "--port" => {
                let port = value.parse();
                wanted.host.port = port.map_err(|_| format!("--port can't be {value}"))?;
            }
            _ => return Err(format!("{name}?\n{USAGE}")),
        }
    }
    Ok(wanted)
}

/// Lets Ctrl+C and a lost connection pass: the update finishes, or goes back, by itself. SIGTERM
/// still ends it, and the next updater does the rest.
#[cfg(unix)]
fn ignore_interruptions() -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    for kind in [SignalKind::interrupt(), SignalKind::hangup()] {
        let mut signal = signal(kind)?;
        tokio::spawn(async move {
            while signal.recv().await.is_some() {
                tracing::warn!("the update can't be left in the middle: it ends by itself");
            }
        });
    }
    Ok(())
}

/// Elsewhere there is nothing to keep it from.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn ignore_interruptions() -> std::io::Result<()> {
    Ok(())
}

fn updater(settings: &Settings, host: Host) -> Result<Updater<Host>, String> {
    let database = Database::new(&settings.database_url, settings.database_limits);
    let database = database.map_err(|error| error.to_string())?;
    let postgres = Postgres::new(&settings.database_url, database);
    let program = std::env::current_exe().and_then(std::fs::canonicalize);
    let program = program.map_err(|error| format!("the installed program: {error}"))?;
    Ok(Updater {
        running: version(),
        places: Places {
            program,
            updates: Updates::new(settings.update_dir.clone()),
        },
        postgres: postgres.map_err(|error| error.to_string())?,
        machine: host,
        forges: Forges::default(),
        keys: Keys::built_in(),
    })
}

/// How an update ended, in a line. What the operator should look at is an error.
fn told(status: &Status) -> Ended {
    let (from, to) = (&status.from_version, &status.to_version);
    let step = status.failed_step.as_deref().unwrap_or("?");
    let why = status.error.as_deref().unwrap_or("?");
    match status.outcome {
        Outcome::Ok => Ok(format!("updated from {from} to {to}")),
        Outcome::Current => Ok(format!("{from} is the newest version")),
        Outcome::RolledBack => Err(format!(
            "the update to {to} failed at {step} ({why}); {from} runs again"
        )),
        Outcome::Refused => Err(format!("nothing was changed: {step}: {why}")),
        Outcome::Failed | Outcome::Running => Err(format!(
            "the update to {to} failed at {step} ({why}); see to the server, then run \
             `renar-server update --recover`"
        )),
    }
}

async fn work(settings: Settings, wanted: Wanted) -> Ended {
    ignore_interruptions().map_err(|error| error.to_string())?;
    let updater = updater(&settings, wanted.host)?;
    if wanted.task == Task::Rest {
        let rest = updater.recover().await.map_err(|error| error.to_string())?;
        return rest.map_or_else(
            || Ok("no update was cut off".to_owned()),
            |status| match status.outcome {
                // Undone is what it was started for.
                Outcome::RolledBack => told(&status).or_else(Ok),
                _ => told(&status),
            },
        );
    }
    let newest = updater.forges.latest(&settings.update_feeds);
    let status = updater.update(newest).await;
    told(&status.map_err(|error| error.to_string())?)
}

/// Updates the server.
pub fn update(given: &[String], root: &Path) -> Ended {
    let wanted = read(given)?;
    if wanted.task == Task::Help {
        return Ok(USAGE.to_owned());
    }
    with_settings(root, |settings| work(settings, wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(line: &str) -> Result<Wanted, String> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        read(&words)
    }

    #[test]
    fn it_is_told_what_to_start_and_where_it_answers() {
        let usual = asked("").expect("nothing is needed");
        let service = Control::Service("renar-server".to_owned());
        assert_eq!((usual.task, usual.host.port), (Task::Newest, 8000));
        assert_eq!(usual.host.control, service);
        let other = asked("--recover --control /opt/control --port 81").expect("options");
        assert_eq!((other.task, other.host.port), (Task::Rest, 81));
        assert_eq!(other.host.control, Control::Program("/opt/control".into()));
        for wrong in ["--port", "--port x", "--version 1.2.3", "1.2.3 x"] {
            assert!(asked(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_needs_a_look_is_an_error() {
        let ended = |outcome| {
            told(&Status {
                outcome,
                ..Status::begun("1.0.0")
            })
        };
        assert!(ended(Outcome::Ok).is_ok() && ended(Outcome::Current).is_ok());
        for outcome in [Outcome::Refused, Outcome::RolledBack, Outcome::Failed] {
            assert!(ended(outcome).is_err());
        }
    }
}

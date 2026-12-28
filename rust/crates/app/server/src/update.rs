/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.502840
+ Revised: 	2026/12/28 09:32:42.964067
*/

//! `renar-server update`: the updater, on the computer it runs on. What it does and why is in
//! `renar-update`.

use std::path::Path;

use renar_outside_forges::{Forges, Keys};
use renar_platform_database::Database;
use renar_platform_settings::Settings;
use renar_platform_updates::{KEPT_DAYS, Outcome, Status, Updates};
use renar_server::version;
use renar_update::{Account, Control, Host, PATIENCE, Places, Postgres, Updater};
use renar_upkeep::commands::{Refusal, Said};

use crate::own::with_settings;

const USAGE: &str = "usage: renar-server update [--recover] [--service NAME | --control PROGRAM]\n\n\
    Installs the newest release, and puts everything back when that fails. An update that was cut\n\
    off is finished or undone first; --recover does only that.\n\n\
    --service  the server's name for systemd (renar-server)\n\
    --control  without systemd: a program that stops or starts the server when it is called with\n\
    \x20          `stop` or `start`, and waits until that is done\n\n\
    Where the server listens is in SERVER_HOST and SERVER_PORT, for it and for this.";
/// Who runs `PostgreSQL`'s programs, see `renar-accounts.conf`.
const POSTGRES: &str = "renar-postgres";

/// What ends an update that went wrong, on a server that systemd runs. By hand the updater would
/// lack the server's settings and the rights its unit gives it. An older unit refuses to be started
/// once it was tried too often, until that is forgotten.
const RECOVER: &str = "sudo systemctl reset-failed renar-update-recover; \
    sudo systemctl start renar-update-recover";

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
    control: Control,
}

fn read(given: &[String]) -> Result<Wanted, Refusal> {
    let wrong = |name: &str| Refusal::Usage(format!("{name}?\n{USAGE}"));
    let mut wanted = Wanted {
        task: Task::Newest,
        control: Control::Service("renar-server".to_owned()),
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
        let value = given.next().ok_or_else(|| wrong(name))?;
        match name.as_str() {
            "--service" => wanted.control = Control::Service(value.clone()),
            "--control" => wanted.control = Control::Program(value.into()),
            _ => return Err(wrong(name)),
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

fn updater(settings: &Settings, control: Control) -> Result<Updater<Host>, String> {
    let database = Database::new(&settings.database_url, settings.database_limits);
    let database = database.map_err(|error| error.to_string())?;
    let account = if cfg!(unix) {
        Account::Named(POSTGRES.to_owned())
    } else {
        Account::Own
    };
    let postgres = Postgres::new(&settings.database_url, database, account);
    let program = std::env::current_exe().and_then(std::fs::canonicalize);
    let program = program.map_err(|error| format!("the installed program: {error}"))?;
    Ok(Updater {
        running: version(),
        places: Places {
            program,
            updates: Updates::new(settings.update_dir.clone()),
        },
        postgres: postgres.map_err(|error| error.to_string())?,
        machine: Host {
            control,
            listen: settings.listen,
            patience: PATIENCE,
        },
        forges: Forges::default(),
        keys: Keys::built_in(),
    })
}

/// How the operator has an update ended that this one couldn't end.
fn by_hand(control: &Control) -> String {
    match control {
        Control::Service(_) => format!("`{RECOVER}`"),
        Control::Program(program) => format!(
            "`renar-server update --recover --control {}` as root, with the server's settings",
            program.display()
        ),
    }
}

/// How an update ended, in a line. What the operator should look at is an error, and then
/// `by_hand` is what to run.
fn told(status: &Status, by_hand: &str) -> Result<String, String> {
    let (from, to) = (&status.from_version, &status.to_version);
    let step = status.failed_step.as_deref().unwrap_or("?");
    let why = status.error.as_deref().unwrap_or("?");
    let kept = status.kept.as_ref().map_or_else(String::new, |name| {
        format!("; what {to} left in the database is kept as {name} for {KEPT_DAYS} days")
    });
    match status.outcome {
        Outcome::Ok => Ok(format!("updated from {from} to {to}")),
        Outcome::Current => Ok(format!("{from} is the newest version")),
        Outcome::RolledBack => Err(format!(
            "the update to {to} failed at {step} ({why}); {from} runs again{kept}"
        )),
        Outcome::Refused => Err(format!("nothing was changed: {step}: {why}")),
        Outcome::Failed | Outcome::Running => Err(format!(
            "the update to {to} failed at {step} ({why}); see to the server, then run \
             {by_hand}{kept}"
        )),
    }
}

async fn work(settings: Settings, wanted: Wanted) -> Said {
    ignore_interruptions().map_err(|error| error.to_string())?;
    let by_hand = by_hand(&wanted.control);
    let updater = updater(&settings, wanted.control)?;
    if wanted.task == Task::Rest {
        let rest = updater.recover().await.map_err(|error| error.to_string())?;
        let Some(status) = rest else {
            return Ok("no update was cut off".to_owned());
        };
        let said = told(&status, &by_hand);
        return Ok(match status.outcome {
            // Undone is what it was started for.
            Outcome::RolledBack => said.unwrap_or_else(|undone| undone),
            _ => said?,
        });
    }
    let newest = updater.forges.latest(&settings.update_feeds);
    let status = updater.update(newest).await;
    let status = status.map_err(|error| error.to_string())?;
    Ok(told(&status, &by_hand)?)
}

/// Updates the server.
pub fn update(given: &[String], root: &Path) -> Said {
    let wanted = read(given)?;
    if wanted.task == Task::Help {
        return Ok(USAGE.to_owned());
    }
    with_settings(root, |settings| work(settings, wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(line: &str) -> Result<Wanted, Refusal> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        read(&words)
    }

    #[test]
    fn it_is_told_what_to_start() {
        let usual = asked("").expect("nothing is needed");
        let service = Control::Service("renar-server".to_owned());
        assert_eq!((usual.task, usual.control), (Task::Newest, service));
        let other = asked("--recover --control /opt/control").expect("options");
        let program = Control::Program("/opt/control".into());
        assert_eq!((other.task, other.control), (Task::Rest, program));
        for wrong in ["--service", "--port 81", "--version 1.2.3", "1.2.3 x"] {
            let refused = asked(wrong).expect_err(wrong);
            assert!(matches!(refused, Refusal::Usage(_)), "{refused:?}");
        }
    }

    #[test]
    fn what_needs_a_look_is_an_error() {
        let ended = |outcome| {
            let status = Status {
                outcome,
                ..Status::begun("1.0.0")
            };
            told(&status, "x")
        };
        assert!(ended(Outcome::Ok).is_ok() && ended(Outcome::Current).is_ok());
        for outcome in [Outcome::Refused, Outcome::RolledBack, Outcome::Failed] {
            assert!(ended(outcome).is_err());
        }
    }

    #[test]
    fn what_it_says_to_run_is_what_runs_there() {
        let status = Status {
            outcome: Outcome::Failed,
            ..Status::begun("1.0.0")
        };
        let said = |control| told(&status, &by_hand(&control)).expect_err("it failed");
        let service = said(Control::Service("renar-server".to_owned()));
        assert!(service.contains("start renar-update-recover`"), "{service}");
        assert!(!service.contains("renar-server update"), "{service}");
        let program = said(Control::Program("/opt/control".into()));
        let words = "`renar-server update --recover --control /opt/control` as root";
        assert!(program.contains(words), "{program}");
    }
}

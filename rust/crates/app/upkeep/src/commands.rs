/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:26.994872
+ Revised: 	2026/12/25 18:37:26.994872
*/

//! What an operator does on the server's own machine: `renar-server site-task title_gc off`. Each
//! goes by the name it has with the Python server (`uv run site-task …`), takes the same
//! arguments and says the same.
//!
//! A command works on the database beside the running server, which reads what was changed
//! within its own time; it opens no port and never makes or changes tables.

mod badges;
mod bans;
mod releases;
mod switches;
mod testers;

use std::io;
use std::pin::Pin;

use renar_api_shared::{ApiError, App};
use renar_platform_database::Failure;

/// Why a command did nothing, or not all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// It was called with something else than it takes.
    Usage(String),
    /// It can't do that. The text is for whoever ran it.
    Refused(String),
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        Self::Refused(format!(
            "the database refused it: {failure}. Anything committed before that point stays."
        ))
    }
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        match error {
            ApiError::Database(failure) => failure.into(),
            other => Self::Refused(format!("{other:?}")),
        }
    }
}

/// What a command says when it is done.
pub type Said = Result<String, Refusal>;
type Work = Pin<Box<dyn Future<Output = Said> + Send>>;

/// Where a command can ask whoever runs it.
#[derive(Debug, Clone, Copy)]
pub struct Console {
    /// Whether a person is there to answer.
    pub is_terminal: bool,
    /// Asks for a line.
    pub ask: fn(&str) -> io::Result<String>,
}

/// What a command was called with.
struct Called {
    app: App,
    arguments: Vec<String>,
    console: Console,
}

/// A command.
pub struct Command {
    /// Its name.
    pub name: &'static str,
    /// What it takes, after its name.
    pub takes: &'static str,
    /// What it does.
    pub about: &'static str,
    work: fn(Called) -> Work,
}

/// Every command.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "admin-unban",
        takes: "IP",
        about: "Lift every ban on an IP address.",
        work: |called| Box::pin(bans::lift(called)),
    },
    Command {
        name: "app-release-delete",
        takes: "ID [--yes]",
        about: "Remove an uploaded app release and its file.",
        work: |called| Box::pin(releases::delete(called)),
    },
    Command {
        name: "app-release-list",
        takes: "",
        about: "List the uploaded app releases.",
        work: |called| Box::pin(releases::list(called)),
    },
    Command {
        name: "badge-backfill",
        takes: "[--user ID]",
        about: "Award the badges already earned by the watches in the database.",
        work: |called| Box::pin(badges::backfill(called)),
    },
    Command {
        name: "site-task",
        takes: "[KEY [on|off]]",
        about: "Show the background tasks, or switch one on or off.",
        work: |called| Box::pin(switches::task(called)),
    },
    Command {
        name: "site-task-interval",
        takes: "KEY MINUTES",
        about: "Set how often a background task runs.",
        work: |called| Box::pin(switches::interval(called)),
    },
    Command {
        name: "tester-list",
        takes: "",
        about: "List the testers and the addresses still waiting.",
        work: |called| Box::pin(testers::list(called)),
    },
];

impl Command {
    /// The command of this name.
    #[must_use]
    pub fn named(name: &str) -> Option<&'static Self> {
        COMMANDS.iter().find(|command| command.name == name)
    }

    /// How to call it, in one line.
    #[must_use]
    pub fn usage(&self) -> String {
        format!("usage: {} {}", self.name, self.takes)
            .trim_end()
            .to_owned()
    }

    /// Does it. `arguments` are those after its name.
    ///
    /// # Errors
    ///
    /// [`Refusal`].
    pub async fn run(&self, app: App, arguments: Vec<String>, console: Console) -> Said {
        if arguments.iter().any(|one| one == "--help" || one == "-h") {
            return Ok(format!("{}\n\n{}", self.usage(), self.about));
        }
        let called = Called {
            app,
            arguments,
            console,
        };
        (self.work)(called).await
    }
}

fn wrong(text: impl Into<String>) -> Refusal {
    Refusal::Usage(text.into())
}

fn refused(text: impl Into<String>) -> Refusal {
    Refusal::Refused(text.into())
}

impl Called {
    /// Takes an option out of the arguments. Whether it was there.
    fn take(&mut self, option: &str) -> bool {
        let before = self.arguments.len();
        self.arguments.retain(|one| one != option);
        self.arguments.len() < before
    }

    /// The arguments, of which there may be so many at most.
    fn at_most<const MOST: usize>(&self) -> Result<[Option<&str>; MOST], Refusal> {
        if let Some(option) = self.arguments.iter().find(|one| one.starts_with("--")) {
            return Err(wrong(format!("unrecognized arguments: {option}")));
        }
        if let Some(more) = self.arguments.get(MOST) {
            return Err(wrong(format!("unrecognized arguments: {more}")));
        }
        Ok(std::array::from_fn(|at| {
            self.arguments.get(at).map(String::as_str)
        }))
    }
}

/// An argument that must be there.
fn needed<'a>(name: &str, given: Option<&'a str>) -> Result<&'a str, Refusal> {
    given.ok_or_else(|| wrong(format!("the following arguments are required: {name}")))
}

/// An argument that is a number.
fn number<T: std::str::FromStr>(name: &str, given: Option<&str>) -> Result<T, Refusal> {
    let given = needed(name, given)?;
    let read = given.trim().parse();
    read.map_err(|_| wrong(format!("argument {name}: invalid int value: '{given}'")))
}

impl Console {
    /// Has the operator type something again before what can't be undone.
    fn confirm(self, expected: &str, what: &str) -> Result<(), Refusal> {
        if !self.is_terminal {
            let reason = "no terminal to confirm on; add --yes to run it from a script";
            return Err(refused(reason));
        }
        let typed = (self.ask)(&format!("Type the {what} to confirm: "));
        let typed = typed.map_err(|error| refused(format!("nothing can be typed: {error}")))?;
        if typed.trim() == expected {
            Ok(())
        } else {
            Err(refused(format!(
                "the {what} typed doesn't match; nothing changed"
            )))
        }
    }
}

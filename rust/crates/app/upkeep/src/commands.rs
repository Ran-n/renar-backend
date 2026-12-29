/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:26.994872
+ Revised: 	2026/12/29 17:07:25.676103
*/

//! What an operator does on the server's own machine: `renar-server site-task title_gc off`. Each
//! goes by the name it has with the Python server (`uv run site-task …`), takes the same
//! arguments and says the same.
//!
//! A command works on the database beside the running server, which reads what was changed
//! within its own time; it opens no port and never makes or changes tables.

mod account_list;
mod accounts;
mod arguments;
mod badges;
mod bans;
mod console;
mod invites;
mod leaks;
mod measures;
mod releases;
mod reports;
mod roles;
mod site;
mod standing;
mod switches;
mod testers;

use std::pin::Pin;

use renar_api_panel::{Acting, Actor, BREACHES, Stop};
use renar_api_shared::{ApiError, App, BUSY, Problem, load_site_settings};
use renar_platform_database::panel::Reason;
use renar_platform_database::{Account, Failure};

use arguments::{Given, Options, needed, number};

pub use console::Console;

/// Whom a command names as the one who acts, in the log and in the decisions it takes.
const SHELL: Actor<'_> = Actor {
    id: None,
    name: "shell",
};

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

/// Why it can't, when it is already in words for whoever ran it.
impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self::Refused(why)
    }
}

/// Only the reason: what was given may be a password.
impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        match error {
            ApiError::Database(failure) => failure.into(),
            ApiError::Refused(_, why) | ApiError::SignedOut(why) | ApiError::Throttled(why, _) => {
                refused(why)
            }
            ApiError::Busy(_) => refused(BUSY),
            ApiError::Explained(_, why) | ApiError::Crash(why) => refused(why),
            ApiError::Invalid(problems) => refused(problems.first().map_or("", Problem::message)),
        }
    }
}

impl From<Stop> for Refusal {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Error(error) => error.into(),
            Stop::Page(_) => refused("only the panel's own pages can do that"),
        }
    }
}

/// What a command says when it is done.
pub type Said = Result<String, Refusal>;
type Work = Pin<Box<dyn Future<Output = Said> + Send>>;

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

/// Every command, in the order they are listed.
const AREAS: &[&[Command]] = &[
    roles::COMMANDS,
    bans::COMMANDS,
    accounts::COMMANDS,
    account_list::COMMANDS,
    standing::COMMANDS,
    testers::COMMANDS,
    measures::COMMANDS,
    reports::COMMANDS,
    invites::COMMANDS,
    leaks::COMMANDS,
    site::COMMANDS,
    switches::COMMANDS,
    badges::COMMANDS,
    releases::COMMANDS,
];

impl Command {
    /// Every one.
    pub fn all() -> impl Iterator<Item = &'static Self> {
        AREAS.iter().copied().flatten()
    }

    /// The command of this name.
    #[must_use]
    pub fn named(name: &str) -> Option<&'static Self> {
        Self::all().find(|command| command.name == name)
    }

    /// How to call it, in one line.
    #[must_use]
    pub fn usage(&self) -> String {
        format!("usage: {} {}", self.name, self.takes)
            .trim_end()
            .to_owned()
    }

    /// The same with what it does, and the rules that a measure may name.
    fn help(&self) -> String {
        let help = format!("{}\n\n{}", self.usage(), self.about);
        if self.takes.contains("RULE") {
            let rules = BREACHES.map(Reason::name).join(", ");
            return format!("{help}\n\nRULE is one of: {rules}");
        }
        help
    }

    /// Does it, with every letter it leaves for afterwards. `arguments` are those after its name.
    ///
    /// # Errors
    ///
    /// [`Refusal`].
    pub async fn run(&self, app: App, arguments: Vec<String>, console: Console) -> Said {
        if arguments.iter().any(|one| one == "--help" || one == "-h") {
            return Ok(self.help());
        }
        let called = Called {
            app: app.clone(),
            arguments,
            console,
        };
        let said = (self.work)(called).await;
        // The program ends after this, and a letter on its way would be lost with it.
        app.settled().await;
        said
    }
}

fn wrong(text: impl Into<String>) -> Refusal {
    Refusal::Usage(text.into())
}

fn refused(text: impl Into<String>) -> Refusal {
    Refusal::Refused(text.into())
}

impl Called {
    /// Tells the arguments apart.
    fn read(&self, options: Options) -> Result<Given<'_>, Refusal> {
        options.read(&self.arguments)
    }

    /// The arguments of a command without options, of which there may be so many at most.
    fn at_most<const MOST: usize>(&self) -> Result<[Option<&str>; MOST], Refusal> {
        self.read(Options::default())?.at_most()
    }

    /// The operator, who does what an admin of the panel does. The site's settings are read first:
    /// a letter's sender and the names held back are among them, and no server runs here to keep
    /// them fresh.
    async fn acting(&self) -> Result<Acting<'_>, Refusal> {
        load_site_settings(&self.app).await?;
        let (app, who) = (&self.app, SHELL);
        Ok(Acting { app, who })
    }

    /// The operator and the account that the only argument names.
    async fn user(&self) -> Result<(Acting<'_>, Account), Refusal> {
        let username = self.read(Options::default())?.only("username")?;
        let acting = self.acting().await?;
        Ok((acting, acting.account_named(username).await?))
    }
}

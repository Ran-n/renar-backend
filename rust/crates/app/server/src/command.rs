/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:39:39.090480
+ Revised: 	2026/12/28 09:32:42.761237
*/

//! `renar-server site-task title_gc off`: a command instead of the server. What it did goes to
//! standard output, and why it didn't to standard error, with exit code 1, or 2 when it was
//! called wrongly.

use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use renar_platform_logging::start_on_console;
use renar_platform_settings::{Env, Settings};
use renar_server::for_a_command;
use renar_upkeep::commands::{Command, Console, Refusal, Said};
use tracing::level_filters::LevelFilter;

use crate::own::{OWN, Own};

const CALLED_WRONGLY: u8 = 2;

/// Every command with what it does.
pub fn list() -> String {
    let line = |(name, about)| format!("  {name:<24} {about}\n");
    let own = OWN.iter().map(|own| (own.name, own.about));
    let all = Command::all().map(|command| (command.name, command.about));
    all.chain(own).map(line).collect()
}

/// Asks on standard error: standard output is for what the command did, which may go to a file.
fn ask(prompt: &str) -> io::Result<String> {
    let mut out = io::stderr().lock();
    out.write_all(prompt.as_bytes())?;
    out.flush()?;
    read_line()
}

fn ask_secret(prompt: &str) -> io::Result<String> {
    rpassword::prompt_password(prompt)
}

fn read_line() -> io::Result<String> {
    let mut typed = String::new();
    io::stdin().read_line(&mut typed)?;
    Ok(typed)
}

fn work(command: &Command, arguments: Vec<String>, root: &Path) -> Said {
    let refused = |error: String| Refusal::Refused(error);
    let settings = Settings::read(Env::of_process(), root);
    let settings = settings.map_err(|error| refused(error.to_string()))?;
    start_on_console(LevelFilter::INFO).map_err(|error| refused(error.to_string()))?;
    let threads = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let threads = threads.map_err(|error| refused(error.to_string()))?;
    let console = Console {
        is_terminal: io::stdin().is_terminal(),
        ask,
        ask_secret,
        read_line,
    };
    threads.block_on(async {
        let app = for_a_command(settings).map_err(|error| refused(error.to_string()))?;
        command.run(app, arguments, console).await
    })
}

/// Does what the program does for itself. Its answer goes where a command's does.
fn run_own(own: &Own, arguments: &[String], root: &Path) -> ExitCode {
    match (own.run)(arguments, root) {
        Ok(said) => say(&said),
        Err(Refusal::Refused(why)) => tell(&format!("{}: {why}", own.name), 1),
        // How it is called is in it.
        Err(Refusal::Usage(why)) => tell(&format!("{}: {why}", own.name), CALLED_WRONGLY),
    }
}

/// Does the command of this name.
pub fn run(name: &str, arguments: Vec<String>, root: &Path) -> ExitCode {
    if let Some(own) = OWN.iter().find(|own| own.name == name) {
        return run_own(own, &arguments, root);
    }
    let Some(command) = Command::named(name) else {
        let known = list();
        return tell(
            &format!("there is no command {name}. There are:\n{known}"),
            CALLED_WRONGLY,
        );
    };
    match work(command, arguments, root) {
        Ok(said) => say(&said),
        Err(Refusal::Refused(why)) => tell(&format!("{name}: {why}"), 1),
        Err(Refusal::Usage(why)) => {
            let usage = command.usage();
            tell(&format!("{usage}\n{name}: error: {why}"), CALLED_WRONGLY)
        }
    }
}

fn say(said: &str) -> ExitCode {
    let written = writeln!(io::stdout(), "{said}");
    written.map_or(ExitCode::FAILURE, |()| ExitCode::SUCCESS)
}

fn tell(why: &str, code: u8) -> ExitCode {
    // Nobody is left to tell when even this can't be written.
    drop(writeln!(io::stderr(), "{why}"));
    ExitCode::from(code)
}

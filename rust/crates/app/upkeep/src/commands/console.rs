/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:02.456664
+ Revised: 	2026/12/25 20:06:23.138569
*/

//! Asking whoever runs a command.

use std::io;

use super::arguments::Given;
use super::{Refusal, refused};

/// How many random bytes a made password has: 24 letters.
const MADE: usize = 18;
/// The option of [`Console::password`].
pub const MAKE_PASSWORD: &str = "--generate-password";

/// Where a command can ask whoever runs it.
#[derive(Debug, Clone, Copy)]
pub struct Console {
    /// Whether a person is there to answer.
    pub is_terminal: bool,
    /// Asks for a line.
    pub ask: fn(&str) -> io::Result<String>,
    /// Asks for a line that isn't shown while it is typed.
    pub ask_secret: fn(&str) -> io::Result<String>,
    /// Reads a line that nobody is asked for, from a script.
    pub read_line: fn() -> io::Result<String>,
}

/// A password for an account.
pub struct Password {
    pub text: String,
    is_made: bool,
}

impl Password {
    /// What was done, with a password that was made: nobody else knows it, so it is shown once.
    pub fn told(&self, done: String) -> String {
        if !self.is_made {
            return done;
        }
        let text = &self.text;
        format!("{done}\nPassword: {text}\nSave it now: it is not shown again.")
    }
}

fn unread(error: &io::Error) -> Refusal {
    refused(format!("nothing can be typed: {error}"))
}

impl Console {
    /// Has the operator type something again before what can't be undone.
    pub(super) fn confirm(self, expected: &str, what: &str) -> Result<(), Refusal> {
        if !self.is_terminal {
            let reason = "no terminal to confirm on; add --yes to run it from a script";
            return Err(refused(reason));
        }
        let typed =
            (self.ask)(&format!("Type the {what} to confirm: ")).map_err(|error| unread(&error))?;
        if typed.trim() == expected {
            Ok(())
        } else {
            Err(refused(format!(
                "the {what} typed doesn't match; nothing changed"
            )))
        }
    }

    /// A password: a new one if the operator asked for that, else typed twice on a terminal, else
    /// the line a script sends. Never an argument, which other programs and the shell's history
    /// would see.
    pub(super) fn password(self, given: &Given<'_>) -> Result<Password, Refusal> {
        let is_made = given.has(MAKE_PASSWORD);
        let text = if is_made {
            renar_api_panel::random_token::<MADE>()
        } else if self.is_terminal {
            self.typed_twice()?
        } else {
            let line = (self.read_line)().map_err(|error| unread(&error))?;
            line.trim_end_matches(['\r', '\n']).to_owned()
        };
        Ok(Password { text, is_made })
    }

    fn typed_twice(self) -> Result<String, Refusal> {
        let typed = (self.ask_secret)("Password: ").map_err(|error| unread(&error))?;
        let again = (self.ask_secret)("Password again: ").map_err(|error| unread(&error))?;
        if typed == again {
            Ok(typed)
        } else {
            Err(refused("the two passwords differ"))
        }
    }
}

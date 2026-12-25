/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.612843
+ Revised: 	2026/12/25 14:35:55.612843
*/

//! How one entry reads, in the files and on the console.

use std::fmt::Write;

use chrono::{DateTime, Local, Utc};
use tracing::Level;

/// The width of the console's column of names.
const NAME_WIDTH: usize = 21;
const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[2m";

/// Whether the console shows colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// Plain text: a file, a pipe, or `NO_COLOR`.
    Plain,
    /// A terminal's colours.
    Colors,
}

/// One thing to log.
#[derive(Debug, Clone)]
pub struct Entry {
    level: Level,
    name: String,
    message: String,
}

impl Entry {
    /// An entry from the module `target`. Control characters in the message are written out, so
    /// nothing a client sent can start a line of its own.
    #[must_use]
    pub fn new(level: Level, target: &str, message: &str) -> Self {
        let name = target
            .strip_prefix("renar_")
            .unwrap_or(target)
            .replace("::", ".");
        let mut shown = String::with_capacity(message.len());
        for char in message.chars() {
            if char.is_control() {
                shown.extend(char.escape_default());
            } else {
                shown.push(char);
            }
        }
        Self {
            level,
            name,
            message: shown,
        }
    }

    /// The entry in a log file: dated, with its full name.
    #[must_use]
    pub fn in_file(&self, now: DateTime<Utc>) -> String {
        let level = match self.level {
            Level::ERROR => "ERROR",
            Level::WARN => "WARNING",
            Level::INFO => "INFO",
            Level::DEBUG | Level::TRACE => "DEBUG",
        };
        let when = now.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S");
        format!("{when} [{level:<8}] {}: {}\n", self.name, self.message)
    }

    /// The entry on the console: the time of day, and columns that line up.
    #[must_use]
    pub fn on_console(&self, now: DateTime<Utc>, paint: Paint) -> String {
        let when = now.with_timezone(&Local).format("%H:%M:%S");
        let (level, color) = match self.level {
            Level::ERROR => ("ERROR", "\x1b[31m"),
            Level::WARN => ("WARN ", "\x1b[33m"),
            Level::INFO => ("INFO ", "\x1b[32m"),
            Level::DEBUG | Level::TRACE => ("DEBUG", "\x1b[36m"),
        };
        let (name, message) = (self.short_name(), &self.message);
        if paint == Paint::Plain {
            return format!("{when} {level} {name} {message}\n");
        }
        let mut line = format!("{DIM}{when}{RESET} {color}{level}{RESET} {DIM}{name}{RESET} ");
        // Writing to a string can't fail.
        let written = if self.level <= Level::WARN {
            writeln!(line, "{color}{message}{RESET}")
        } else {
            writeln!(line, "{message}")
        };
        debug_assert!(written.is_ok());
        line
    }

    /// The name fitted to its column: cut on the left, since its end tells most.
    fn short_name(&self) -> String {
        let length = self.name.chars().count();
        if length <= NAME_WIDTH {
            return format!("{:<NAME_WIDTH$}", self.name);
        }
        let end: String = self.name.chars().skip(length + 1 - NAME_WIDTH).collect();
        format!("…{end}")
    }
}

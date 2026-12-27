/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.551043
+ Revised: 	2026/12/27 21:29:41.847275
*/

//! Logging, as the Python server does it: a skimmable console, a file with everything and one
//! with warnings and up, both a new one every day.
//!
//! ```text
//! 20:49:57 INFO  api_shared.guard      username checks from 203.0.113.7 over 60 a minute
//! ```
//!
//! What to write is the caller's care: an id or an address, never a name, an e-mail, a password,
//! a token or the text of a database error. Two things are made sure of here: a request line
//! never shows what is private in its query, and a line stays one line whatever it quotes.

mod access;
mod daily;
mod layer;
mod line;
mod writer;

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};

use tracing::level_filters::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;

pub use access::{ACCESS, is_quiet, redacted};
pub use daily::{DailyFile, KEPT_DAYS};
pub use layer::Lines;
pub use line::{Entry, Paint};
pub use writer::Writing;

/// The file with every line.
pub const LOG_FILE: &str = "renar-backend.log";
/// The file with warnings and errors only.
pub const ERRORS_FILE: &str = "renar-backend-errors.log";

/// Logging couldn't be started.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// A log file can't be written.
    #[error("the log file {0} can't be opened: {1}")]
    File(PathBuf, #[source] io::Error),
    /// There is no thread to write them.
    #[error("the thread that writes the log can't start: {0}")]
    Thread(#[source] io::Error),
    /// Something else in this process already logs.
    #[error("logging was already started")]
    Started(#[from] tracing::subscriber::SetGlobalDefaultError),
}

/// Starts logging: `level` and up, to standard error and to the files of `folder`. Keep what it
/// gives until the program ends: dropping it waits for the last lines.
///
/// # Errors
///
/// When a file can't be opened, no thread can start, or logging was started before.
pub fn start(level: LevelFilter, folder: &Path) -> Result<Writing, StartError> {
    let open = |name| {
        let path = folder.join(name);
        DailyFile::open(&path).map_err(|error| StartError::File(path, error))
    };
    let files = (open(LOG_FILE)?, open(ERRORS_FILE)?);
    let (lines, writing) = Lines::new(level, files, paint()).map_err(StartError::Thread)?;
    begin(lines)?;
    Ok(writing)
}

/// Starts logging to standard error only: for a command, because the files are the running
/// server's, and two programs can't both start a new one at midnight.
///
/// # Errors
///
/// When logging was started before.
pub fn start_on_console(level: LevelFilter) -> Result<(), StartError> {
    begin(Lines::on_console(level, paint()))
}

fn paint() -> Paint {
    let colors = io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    if colors { Paint::Colors } else { Paint::Plain }
}

fn begin(lines: Lines) -> Result<(), StartError> {
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(lines))?;
    Ok(())
}

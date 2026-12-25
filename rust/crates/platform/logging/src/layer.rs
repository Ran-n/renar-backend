/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.485280
+ Revised: 	2026/12/25 18:51:24.934085
*/

//! Takes what the server logs and writes it where it belongs.

use std::fmt::{self, Write as _};
use std::io::{self, Write as _};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use crate::access::{ACCESS, is_quiet, redacted};
use crate::{DailyFile, Entry, Paint};

/// Writes every entry to the console and the files, if there are any.
pub struct Lines {
    level: LevelFilter,
    files: Option<Files>,
    paint: Paint,
}

struct Files {
    everything: Mutex<DailyFile>,
    warnings: Mutex<DailyFile>,
}

/// The text of an event: its message, then any other field as `name=value`.
#[derive(Default)]
struct Text(String);

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let written = if field.name() == "message" {
            write!(self.0, "{value:?}")
        } else {
            write!(self.0, " {}={value:?}", field.name())
        };
        debug_assert!(written.is_ok(), "writing to a string can't fail");
    }
}

fn write_to(file: &Mutex<DailyFile>, line: &str, now: DateTime<Utc>) {
    let written = file
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .write(line, now);
    if let Err(error) = written {
        to_console(&format!("a log file can't be written: {error}\n"));
    }
}

fn to_console(line: &str) {
    // With standard error closed there is nowhere left to say so.
    drop(io::stderr().lock().write_all(line.as_bytes()));
}

impl Files {
    fn write(&self, (level, line): (Level, &str), now: DateTime<Utc>) {
        write_to(&self.everything, line, now);
        if level <= Level::WARN {
            write_to(&self.warnings, line, now);
        }
    }
}

impl Lines {
    /// Writes `level` and up to `files`: the one for everything, and the one for warnings.
    #[must_use]
    pub fn new(level: LevelFilter, files: (DailyFile, DailyFile), paint: Paint) -> Self {
        let files = Files {
            everything: Mutex::new(files.0),
            warnings: Mutex::new(files.1),
        };
        Self {
            level,
            files: Some(files),
            paint,
        }
    }

    /// Writes `level` and up to the console only.
    #[must_use]
    pub const fn on_console(level: LevelFilter, paint: Paint) -> Self {
        Self {
            level,
            files: None,
            paint,
        }
    }
}

impl<S: Subscriber> Layer<S> for Lines {
    /// Other people's crates only get to warn: at lower levels they tell what they send.
    fn enabled(&self, metadata: &Metadata<'_>, _: Context<'_, S>) -> bool {
        let ours = metadata.target().starts_with("renar_") || metadata.target() == ACCESS;
        *metadata.level() <= self.level && (ours || *metadata.level() <= Level::WARN)
    }

    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let (level, target) = (*event.metadata().level(), event.metadata().target());
        let mut text = Text::default();
        event.record(&mut text);
        let is_access = target == ACCESS;
        let message = if is_access { redacted(&text.0) } else { text.0 };
        let (entry, now) = (Entry::new(level, target, &message), Utc::now());
        if let Some(files) = &self.files {
            files.write((level, &entry.in_file(now)), now);
        }
        if !(is_access && is_quiet(&message)) {
            to_console(&entry.on_console(now, self.paint));
        }
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.485280
+ Revised: 	2026/12/27 18:12:54.174273
*/

//! Takes what the server logs and writes it where it belongs.

use std::fmt::{self, Write as _};
use std::io::{self, Write as _};

use chrono::Utc;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use crate::access::{ACCESS, is_quiet, redacted};
use crate::writer::{Files, Line, Queue, Shown, Writing, write_beside};
use crate::{DailyFile, Entry, Paint};

/// Writes every entry to the console and the files, if there are any.
pub struct Lines {
    level: LevelFilter,
    to: To,
}

enum To {
    /// The thread that writes the files and the console.
    Queue(Queue),
    /// The console, before going on.
    Console(Paint),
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

pub fn to_console(line: &str) {
    // With standard error closed there is nowhere left to say so.
    drop(io::stderr().lock().write_all(line.as_bytes()));
}

impl Lines {
    /// Writes `level` and up to the console and to `files`: the one for everything, and the one
    /// for warnings. A thread of its own does so while what comes with this is kept.
    ///
    /// # Errors
    ///
    /// When the system has no thread to give.
    pub fn new(
        level: LevelFilter,
        (everything, warnings): (DailyFile, DailyFile),
        paint: Paint,
    ) -> io::Result<(Self, Writing)> {
        let files = Files {
            everything,
            warnings,
            paint,
        };
        let (queue, writing) = write_beside(files)?;
        let to = To::Queue(queue);
        Ok((Self { level, to }, writing))
    }

    /// Writes `level` and up to the console only, each line before the program goes on: a command
    /// may end right after one.
    #[must_use]
    pub const fn on_console(level: LevelFilter, paint: Paint) -> Self {
        Self {
            level,
            to: To::Console(paint),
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
        let (entry, at) = (Entry::new(level, target, &message), Utc::now());
        let shown = if is_access && is_quiet(&message) {
            Shown::InFiles
        } else {
            Shown::Everywhere
        };
        match &self.to {
            To::Queue(queue) => queue.leave(Line {
                level,
                entry,
                at,
                shown,
            }),
            To::Console(paint) if shown == Shown::Everywhere => {
                to_console(&entry.on_console(at, *paint));
            }
            To::Console(_) => {}
        }
    }
}

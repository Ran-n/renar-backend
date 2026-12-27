/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 18:13:07.677909
+ Revised: 	2026/12/27 21:29:41.909322
*/

//! The thread that writes the lines of the server, so that no request ever waits for the disk or
//! the console. Lines wait for it in a queue. When that is full, a line is lost instead of holding
//! anybody up, and the log says how many were.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, Utc};
use tracing::Level;

use crate::layer::to_console;
use crate::{DailyFile, Entry, Paint};

/// How many lines wait at most: some seconds of a very busy server, in a few megabytes.
const WAITING: usize = 10_000;
/// How long the last lines may take once the program ends.
const LAST_LINES: Duration = Duration::from_secs(5);
const TRY_AGAIN: Duration = Duration::from_millis(5);
/// How long the thread waits for a line before it looks whether another day began.
const LOOK_EVERY: Duration = Duration::from_mins(10);

/// Whether an entry is for the console too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Everywhere,
    InFiles,
}

/// An entry on its way to the files.
pub struct Line {
    pub level: Level,
    pub entry: Entry,
    pub at: DateTime<Utc>,
    pub shown: Shown,
}

enum Message {
    Line(Line),
    End,
}

/// The file for everything, and the one for warnings.
pub struct Files {
    pub everything: DailyFile,
    pub warnings: DailyFile,
    pub paint: Paint,
}

fn tell(done: io::Result<()>) {
    if let Err(error) = done {
        to_console(&format!(
            "a log file can't be written or deleted: {error}\n"
        ));
    }
}

fn write_to(file: &mut DailyFile, line: &str, now: DateTime<Utc>) {
    tell(file.write(line, now));
}

impl Files {
    fn write(&mut self, line: &Line) {
        let text = line.entry.in_file(line.at);
        write_to(&mut self.everything, &text, line.at);
        if line.level <= Level::WARN {
            write_to(&mut self.warnings, &text, line.at);
        }
        if line.shown == Shown::Everywhere {
            to_console(&line.entry.on_console(line.at, self.paint));
        }
    }

    /// Once a day, puts both files away and deletes the old ones, also the one that has nothing to
    /// write. `tidied` is the last day it did.
    fn tidy(&mut self, tidied: &mut Option<NaiveDate>, now: DateTime<Utc>) {
        if tidied.replace(now.date_naive()) != Some(now.date_naive()) {
            tell(self.everything.tidy(now));
            tell(self.warnings.tidy(now));
        }
    }

    /// Writes what comes until it is told to end.
    fn keep(mut self, lines: &Receiver<Message>, lost: &AtomicU64) {
        let mut tidied = None;
        loop {
            self.tidy(&mut tidied, Utc::now());
            let line = match lines.recv_timeout(LOOK_EVERY) {
                Ok(Message::Line(line)) => line,
                Err(RecvTimeoutError::Timeout) => continue,
                Ok(Message::End) | Err(RecvTimeoutError::Disconnected) => break,
            };
            self.write(&line);
            let lost = lost.swap(0, Ordering::Relaxed);
            if lost > 0 {
                let text = format!("{lost} lines are lost: they came faster than they are written");
                self.write(&Line {
                    level: Level::WARN,
                    entry: Entry::new(Level::WARN, module_path!(), &text),
                    at: line.at,
                    shown: Shown::Everywhere,
                });
            }
        }
    }
}

/// Where lines are left for the thread.
pub struct Queue {
    lines: SyncSender<Message>,
    lost: Arc<AtomicU64>,
    paint: Paint,
}

impl Queue {
    /// Leaves a line, at once. After the thread has ended it goes to the console.
    pub fn leave(&self, line: Line) {
        match self.lines.try_send(Message::Line(line)) {
            Ok(()) | Err(TrySendError::Disconnected(Message::End)) => {}
            Err(TrySendError::Full(_)) => {
                self.lost.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Disconnected(Message::Line(line))) => {
                to_console(&line.entry.on_console(line.at, self.paint));
            }
        }
    }
}

/// The thread at work. Dropping this waits until it has written every line left so far, for a few
/// seconds at most: keep it until the program ends.
#[must_use = "the last lines are lost without it"]
pub struct Writing {
    lines: SyncSender<Message>,
    ended: Receiver<()>,
}

impl Drop for Writing {
    fn drop(&mut self) {
        let end = Instant::now() + LAST_LINES;
        while let Err(TrySendError::Full(_)) = self.lines.try_send(Message::End) {
            if Instant::now() >= end {
                break;
            }
            thread::sleep(TRY_AGAIN);
        }
        let left = end.saturating_duration_since(Instant::now());
        // The thread says nothing: it lets go of its end when it is done.
        if self.ended.recv_timeout(left) == Err(RecvTimeoutError::Timeout) {
            to_console("the last lines of the log couldn't be written in time\n");
        }
    }
}

/// Starts the thread.
///
/// # Errors
///
/// When the system has no thread to give.
pub fn write_beside(files: Files) -> io::Result<(Queue, Writing)> {
    let (lines, left) = sync_channel(WAITING);
    let (working, ended) = sync_channel(0);
    let queue = Queue {
        lines: lines.clone(),
        lost: Arc::default(),
        paint: files.paint,
    };
    let lost = Arc::clone(&queue.lost);
    thread::Builder::new()
        .name("log".to_owned())
        .spawn(move || {
            let _working = working;
            files.keep(&left, &lost);
        })?;
    Ok((queue, Writing { lines, ended }))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn line(text: &str) -> Line {
        Line {
            level: Level::INFO,
            entry: Entry::new(Level::INFO, "renar_x", text),
            at: Utc::now(),
            shown: Shown::InFiles,
        }
    }

    fn files(folder: &Path) -> Files {
        let open = |name| DailyFile::open(&folder.join(name)).expect("a file");
        Files {
            everything: open("all.log"),
            warnings: open("errors.log"),
            paint: Paint::Plain,
        }
    }

    #[test]
    fn a_full_queue_loses_lines_and_says_how_many() {
        let folder = std::env::temp_dir().join(format!("renar-log-full-{}", std::process::id()));
        let (lines, left) = sync_channel(2);
        let queue = Queue {
            lines: lines.clone(),
            lost: Arc::default(),
            paint: Paint::Plain,
        };
        for text in ["first", "second", "third", "fourth"] {
            queue.leave(line(text));
        }
        let files = files(&folder);
        let lost = Arc::clone(&queue.lost);
        let written = thread::spawn(move || files.keep(&left, &lost));
        lines.send(Message::End).expect("it listens");
        written.join().expect("it ends");
        let read = |name| std::fs::read_to_string(folder.join(name)).expect("a file");
        let all = read("all.log");
        let ends: Vec<_> = all.lines().map(|line| &line[20..]).collect();
        let lost = "[WARNING ] platform_logging.writer: 2 lines are lost: they came faster than they are written";
        assert_eq!(ends, ["[INFO    ] x: first", lost, "[INFO    ] x: second"]);
        assert!(read("errors.log").contains("2 lines are lost"));
        std::fs::remove_dir_all(&folder).expect("the folder goes");
    }

    #[test]
    fn every_line_is_written_before_the_end() {
        let folder = std::env::temp_dir().join(format!("renar-log-end-{}", std::process::id()));
        let (queue, writing) = write_beside(files(&folder)).expect("a thread");
        for number in 0..1000 {
            queue.leave(line(&number.to_string()));
        }
        drop(writing);
        let all = std::fs::read_to_string(folder.join("all.log")).expect("a file");
        let numbers: Vec<_> = all
            .lines()
            .filter_map(|line| line.rsplit(' ').next())
            .collect();
        let expected: Vec<_> = (0..1000).map(|number| number.to_string()).collect();
        assert_eq!(numbers, expected);
        std::fs::remove_dir_all(&folder).expect("the folder goes");
    }
}

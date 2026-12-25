/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.422337
+ Revised: 	2026/12/25 14:35:55.422337
*/

//! A log file that starts anew every day, midnight UTC, and is kept for thirty: what the privacy
//! policy promises.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, Utc};

/// How many days' files are kept beside the present one.
pub const KEPT_DAYS: usize = 30;

/// A log file and the day its lines are of.
pub struct DailyFile {
    path: PathBuf,
    day: NaiveDate,
    file: File,
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl DailyFile {
    /// Opens the file, or goes on with the one a restart left.
    ///
    /// # Errors
    ///
    /// When its folder can't be made or the file can't be written.
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = append(path)?;
        let written = DateTime::<Utc>::from(file.metadata()?.modified()?);
        Ok(Self {
            path: path.to_owned(),
            day: written.date_naive(),
            file,
        })
    }

    /// Writes a line, in a new file when `now` is another day.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn write(&mut self, line: &str, now: DateTime<Utc>) -> io::Result<()> {
        let today = now.date_naive();
        if today > self.day {
            self.turn(today)?;
        }
        self.file.write_all(line.as_bytes())
    }

    /// Puts the file away under its day's name and starts one for `today`.
    fn turn(&mut self, today: NaiveDate) -> io::Result<()> {
        // Windows doesn't rename an open file: this one gives way to a handle on nothing.
        self.file = append(&self.dated(".next"))?;
        let kept = fs::rename(&self.path, self.dated(&format!(".{}", self.day)));
        self.file = append(&self.path)?;
        self.day = today;
        fs::remove_file(self.dated(".next"))?;
        kept?;
        self.forget_old()
    }

    fn dated(&self, end: &str) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(end);
        name.into()
    }

    fn forget_old(&self) -> io::Result<()> {
        let mut kept = self.earlier()?;
        kept.sort();
        let extra = kept.len().saturating_sub(KEPT_DAYS);
        kept.iter().take(extra).try_for_each(fs::remove_file)
    }

    /// The files of earlier days.
    fn earlier(&self) -> io::Result<Vec<PathBuf>> {
        let (Some(folder), Some(name)) = (self.path.parent(), self.path.file_name()) else {
            return Ok(Vec::new());
        };
        let is_day = |found: &OsString| {
            let end = found
                .to_str()
                .zip(name.to_str())
                .and_then(|(found, name)| found.strip_prefix(name));
            end.and_then(|end| end.strip_prefix('.'))
                .is_some_and(|day| day.parse::<NaiveDate>().is_ok())
        };
        let names = fs::read_dir(folder)?.map(|entry| entry.map(|entry| entry.file_name()));
        let names = names.collect::<io::Result<Vec<_>>>()?;
        Ok(names
            .iter()
            .filter(|name| is_day(name))
            .map(|name| folder.join(name))
            .collect())
    }
}

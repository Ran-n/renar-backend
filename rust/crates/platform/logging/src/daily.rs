/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.422337
+ Revised: 	2026/12/27 21:29:41.783458
*/

//! A log file that starts anew every day, midnight UTC, and is deleted after thirty: what the privacy
//! policy promises. The day in a file's name counts, not how many files there are.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, Utc};

/// How many days a file is kept after its own.
pub const KEPT_DAYS: i64 = 30;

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
        let is_new_day = now.date_naive() > self.day;
        let tidied = if is_new_day { self.tidy(now) } else { Ok(()) };
        self.file.write_all(line.as_bytes())?;
        tidied
    }

    /// Starts a new file when `now` is another day, also when nothing is to be written, and deletes
    /// those that are too old.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn tidy(&mut self, now: DateTime<Utc>) -> io::Result<()> {
        let today = now.date_naive();
        if today > self.day {
            if self.file.metadata()?.len() > 0 {
                self.turn(today)?;
            }
            self.day = today;
        }
        self.forget_old(today)
    }

    /// Puts the file away under its day's name and starts one for `today`.
    fn turn(&mut self, today: NaiveDate) -> io::Result<()> {
        // Windows doesn't rename an open file: this one gives way to a handle on nothing.
        self.file = append(&self.dated(".next"))?;
        let kept = fs::rename(&self.path, self.dated(&format!(".{}", self.day)));
        self.file = append(&self.path)?;
        self.day = today;
        fs::remove_file(self.dated(".next"))?;
        kept
    }

    fn dated(&self, end: &str) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(end);
        name.into()
    }

    /// Deletes what it can, and gives the first failure.
    fn forget_old(&self, today: NaiveDate) -> io::Result<()> {
        let is_old = |day: NaiveDate| (today - day).num_days() > KEPT_DAYS;
        let old = self.earlier()?.into_iter().filter(|(_, day)| is_old(*day));
        old.map(|(path, _)| fs::remove_file(path))
            .fold(Ok(()), Result::and)
    }

    /// The files of earlier days, each with its day.
    fn earlier(&self) -> io::Result<Vec<(PathBuf, NaiveDate)>> {
        let (Some(folder), Some(name)) = (self.path.parent(), self.path.file_name()) else {
            return Ok(Vec::new());
        };
        let day_of = |found: &OsString| {
            let end = found.to_str()?.strip_prefix(name.to_str()?)?;
            end.strip_prefix('.')?.parse::<NaiveDate>().ok()
        };
        let names = fs::read_dir(folder)?.map(|entry| entry.map(|entry| entry.file_name()));
        let names = names.collect::<io::Result<Vec<_>>>()?;
        let dated = names
            .iter()
            .filter_map(|name| Some((folder.join(name), day_of(name)?)));
        Ok(dated.collect())
    }
}

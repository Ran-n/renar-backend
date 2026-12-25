/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.713859
+ Revised: 	2026/12/25 19:45:12.046975
*/

//! The JSON files of an export, written to the disk as they are read from the database, so that
//! the longest library is never in memory whole. They are indented: people open them too.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use chrono::{DateTime, Utc};
use renar_api_shared::ApiError;
use serde::{Serialize, Serializer};

/// A failure of the disk.
pub fn unwritten(error: &io::Error) -> ApiError {
    ApiError::Crash(format!("an export can't be written: {error}"))
}

/// A moment as Python writes one: `2026-01-02T03:04:05.123456+00:00`.
pub fn iso<S: Serializer>(moment: &DateTime<Utc>, to: S) -> Result<S::Ok, S::Error> {
    let is_whole = moment.timestamp_subsec_micros() == 0;
    let form = if is_whole {
        "%Y-%m-%dT%H:%M:%S+00:00"
    } else {
        "%Y-%m-%dT%H:%M:%S%.6f+00:00"
    };
    to.collect_str(&moment.format(form))
}

/// The same of one that may be missing.
#[expect(clippy::ref_option, reason = "serde gives a field as it is")]
pub fn some_iso<S: Serializer>(moment: &Option<DateTime<Utc>>, to: S) -> Result<S::Ok, S::Error> {
    match moment {
        Some(moment) => iso(moment, to),
        None => to.serialize_none(),
    }
}

/// The same of a list of them.
pub fn isos<S: Serializer>(moments: &[DateTime<Utc>], to: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Iso(#[serde(serialize_with = "iso")] DateTime<Utc>);
    to.collect_seq(moments.iter().map(|moment| Iso(*moment)))
}

/// Writes a whole file.
pub fn object(path: &Path, content: &impl Serialize) -> Result<(), ApiError> {
    let file = File::create(path).map_err(|error| unwritten(&error))?;
    let mut file = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut file, content)
        .map_err(io::Error::from)
        .and_then(|()| file.flush())
        .map_err(|error| unwritten(&error))
}

/// A file that is a list, written a few rows at a time.
pub struct List {
    file: BufWriter<File>,
    is_empty: bool,
}

impl List {
    /// Begins one.
    pub fn new(path: &Path) -> Result<Self, ApiError> {
        let file = File::create(path).map_err(|error| unwritten(&error))?;
        let mut file = BufWriter::new(file);
        file.write_all(b"[").map_err(|error| unwritten(&error))?;
        Ok(Self {
            file,
            is_empty: true,
        })
    }

    /// Adds rows.
    pub fn add(&mut self, rows: &[impl Serialize]) -> Result<(), ApiError> {
        for row in rows {
            let between: &[u8] = if self.is_empty { b"\n" } else { b",\n" };
            self.is_empty = false;
            self.file
                .write_all(between)
                .and_then(|()| Ok(serde_json::to_writer_pretty(&mut self.file, row)?))
                .map_err(|error| unwritten(&error))?;
        }
        Ok(())
    }

    /// Ends it.
    pub fn end(mut self) -> Result<(), ApiError> {
        let ended = self.file.write_all(b"\n]").and_then(|()| self.file.flush());
        ended.map_err(|error| unwritten(&error))
    }
}

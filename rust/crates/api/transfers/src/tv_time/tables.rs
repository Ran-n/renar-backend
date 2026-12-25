/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.072870
+ Revised: 	2026/12/25 19:45:13.561159
*/

//! The tables in an export, read row by row. A cell weighs far more in memory than in the file,
//! and its uploader decides how many there are, so only the rows and columns that are used are
//! ever kept, and all of them are counted.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::rc::Rc;

use csv::{ByteRecord, Reader, ReaderBuilder};

use crate::archives::patience::Patience;
use crate::archives::zipped::Zipped;
use crate::limits::{LONGEST_CELL, LONGEST_ROW, MOST_CELLS, MOST_COMMAS, MOST_READ, ROW_COST};
use crate::refusal::{Refusal, disk};

/// One of the tables of an export.
#[derive(Debug, Clone, Copy)]
pub struct Table {
    /// How its name in the archive ends: exports have them in a folder.
    pub name: &'static str,
    /// The columns that are read, by whose places a row gives its cells.
    pub columns: &'static [&'static str],
    /// The first column must be there: without it the rows say nothing.
    pub is_keyed: bool,
}

/// A row of a table.
pub struct Cells<'a> {
    record: &'a ByteRecord,
    places: &'a [Option<usize>],
}

impl Cells<'_> {
    /// The cell in one of the table's columns. None when the row is too short or the table
    /// hasn't got it.
    pub fn get(&self, column: usize) -> Option<String> {
        let place = (*self.places.get(column)?)?;
        let cell = self.record.get(place)?;
        Some(String::from_utf8_lossy(cell).into_owned())
    }

    /// The same, empty when it isn't there.
    pub fn text(&self, column: usize) -> String {
        self.get(column).unwrap_or_default()
    }

    /// Whether the cell is this.
    pub fn is(&self, column: usize, text: &str) -> bool {
        let place = self.places.get(column).copied().flatten();
        place.and_then(|place| self.record.get(place)) == Some(text.as_bytes())
    }
}

/// Counts the commas that go by.
struct Commas<W> {
    to: W,
    count: u64,
}

impl<W: Write> Write for Commas<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.to.write(bytes)?;
        let commas = bytes[..written].iter().filter(|byte| **byte == b',');
        self.count += u64::try_from(commas.count()).unwrap_or(u64::MAX);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// A file that ends in an error when one row takes too much of it: a quote that is never closed
/// makes one row of the whole file.
struct ByRow {
    file: BufReader<File>,
    /// What was read since the last row was done.
    read: Rc<Cell<u64>>,
}

impl Read for ByRow {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.read.get() > LONGEST_ROW {
            return Err(io::Error::other("a row is too long"));
        }
        let read = self.file.read(buffer)?;
        let more = u64::try_from(read).unwrap_or(u64::MAX);
        self.read.set(self.read.get().saturating_add(more));
        Ok(read)
    }
}

/// The tables of one export.
pub struct Tables<'a> {
    archive: Zipped,
    names: Vec<String>,
    /// Where a table is put while it is read.
    place: PathBuf,
    patience: &'a Patience,
    bytes_left: u64,
    cells: u64,
}

fn damaged(error: &csv::Error) -> Refusal {
    let kind = std::mem::discriminant(error.kind());
    tracing::info!("a table of an export can't be parsed: {kind:?}");
    Refusal::Damaged
}

/// Where the columns of a table are, by its first row. Of two of one name the last counts.
fn places(table: &Table, header: &ByteRecord) -> Vec<Option<usize>> {
    let place = |column: &&str| {
        let cells: Vec<&[u8]> = header.iter().collect();
        cells.iter().rposition(|cell| *cell == column.as_bytes())
    };
    table.columns.iter().map(place).collect()
}

/// Passes over the mark that some programs begin a file with.
fn skip_mark(file: &mut (impl Read + Seek)) -> io::Result<()> {
    let mut mark = Vec::new();
    file.by_ref().take(3).read_to_end(&mut mark)?;
    if mark != b"\xEF\xBB\xBF" {
        file.seek(SeekFrom::Start(0))?;
    }
    Ok(())
}

impl<'a> Tables<'a> {
    /// The tables in an archive, each of which is put at `place` while it is read.
    pub fn of(archive: Zipped, place: PathBuf, patience: &'a Patience) -> Result<Self, Refusal> {
        archive.require_unique()?;
        Ok(Self {
            names: archive.names()?,
            archive,
            place,
            patience,
            bytes_left: MOST_READ,
            cells: 0,
        })
    }

    /// Unpacks a table. Whether the export has it.
    fn unpack(&mut self, table: &Table) -> Result<bool, Refusal> {
        let place = self
            .names
            .iter()
            .position(|name| name.ends_with(table.name));
        let Some(place) = place else {
            return Ok(false);
        };
        let file = File::create(&self.place).map_err(disk("a table can't be unpacked"))?;
        let mut commas = Commas {
            to: BufWriter::new(file),
            count: 0,
        };
        let read = self.archive.unpack((place, &mut commas), self.bytes_left)?;
        commas.flush().map_err(disk("a table can't be unpacked"))?;
        self.bytes_left -= read;
        if commas.count > MOST_COMMAS {
            return Err(Refusal::TooLarge);
        }
        Ok(true)
    }

    fn count(&mut self, places: &[Option<usize>]) -> Result<(), Refusal> {
        let cells = places.iter().flatten().count();
        self.cells += ROW_COST + u64::try_from(cells).unwrap_or(u64::MAX);
        if self.cells > MOST_CELLS {
            return Err(Refusal::TooLarge);
        }
        Ok(())
    }

    /// The unpacked table. `read` counts the bytes of the row being read, which has a limit.
    fn opened(&self, read: &Rc<Cell<u64>>) -> Result<Reader<ByRow>, Refusal> {
        let unread = disk("a table can't be read");
        let mut file = BufReader::new(File::open(&self.place).map_err(&unread)?);
        skip_mark(&mut file).map_err(&unread)?;
        let by_row = ByRow {
            file,
            read: Rc::clone(read),
        };
        let mut builder = ReaderBuilder::new();
        builder.has_headers(false).flexible(true);
        Ok(builder.from_reader(by_row))
    }

    /// Gives every row of a table to `row`. An export without the table has no rows.
    ///
    /// # Errors
    ///
    /// When the table is damaged or too large.
    pub fn each(&mut self, table: &Table, mut row: impl FnMut(&Cells<'_>)) -> Result<(), Refusal> {
        if !self.unpack(table)? {
            return Ok(());
        }
        let read = Rc::new(Cell::new(0));
        let mut rows = self.opened(&read)?;
        let mut record = ByteRecord::new();
        if !next(&mut rows, &mut record)? {
            return Ok(());
        }
        let places = places(table, &record);
        loop {
            self.patience.check()?;
            read.set(0);
            if !next(&mut rows, &mut record)? {
                return Ok(());
            }
            let is_keyed = !table.is_keyed || places.first().copied().flatten().is_some();
            if !is_keyed || record.iter().any(|cell| cell.len() > LONGEST_CELL) {
                return Err(Refusal::Damaged);
            }
            self.count(&places)?;
            row(&Cells {
                record: &record,
                places: &places,
            });
        }
    }
}

/// Reads the next row. `false` when there is none left.
fn next(rows: &mut Reader<ByRow>, record: &mut ByteRecord) -> Result<bool, Refusal> {
    rows.read_byte_record(record)
        .map_err(|error| damaged(&error))
}

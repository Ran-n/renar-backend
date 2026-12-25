/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:58.070889
+ Revised: 	2026/12/25 19:45:11.786509
*/

//! ZIP archives, the form of TV Time's exports.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use zip::result::ZipError;
use zip::{CompressionMethod, ZipArchive};

use super::patience::{Patience, Watched};
use crate::limits::MOST_ENTRIES;
use crate::refusal::{Refusal, disk};

/// What every file in an archive's list begins with.
const ENTRY: &[u8; 4] = b"PK\x01\x02";

/// An archive whose list of files was read.
pub struct Zipped {
    archive: ZipArchive<Watched<BufReader<File>>>,
    patience: Patience,
}

/// How often the mark of a listed file is in there. An archive says itself how many files it has,
/// and is believed by whoever makes room for them.
fn entries(file: &mut impl Read, patience: &Patience) -> Result<usize, Refusal> {
    let (mut count, mut matched) = (0, 0);
    let mut piece = vec![0; 64 * 1024];
    loop {
        patience.check()?;
        let read = file.read(&mut piece);
        let read = read.map_err(disk("an upload can't be read"))?;
        if read == 0 {
            return Ok(count);
        }
        for byte in &piece[..read] {
            matched = match ENTRY.get(matched) {
                Some(next) if next == byte => matched + 1,
                _ => usize::from(*byte == ENTRY[0]),
            };
            if matched == ENTRY.len() {
                (count, matched) = (count + 1, 0);
            }
        }
    }
}

fn is_bounded(method: CompressionMethod) -> bool {
    matches!(
        method,
        CompressionMethod::Stored | CompressionMethod::Deflated
    )
}

impl Zipped {
    /// Opens an upload. None when it isn't a ZIP archive.
    ///
    /// # Errors
    ///
    /// When it is one with too many files, or packed in a way that has no bounds.
    pub fn open(path: &Path, patience: &Patience) -> Result<Option<Self>, Refusal> {
        let file = File::open(path).map_err(disk("an upload can't be opened"))?;
        let mut file = BufReader::new(file);
        if entries(&mut file, patience)? > MOST_ENTRIES {
            return Err(Refusal::TooLarge);
        }
        let begun = file.seek(SeekFrom::Start(0));
        begun.map_err(disk("an upload can't be read"))?;
        let archive = match ZipArchive::new(Watched::new(file, patience.clone())) {
            Ok(archive) => archive,
            Err(error) => {
                patience.check()?;
                let kind = std::mem::discriminant(&error);
                tracing::info!("an upload isn't a readable ZIP archive: {kind:?}");
                return Ok(None);
            }
        };
        let mut zipped = Self {
            archive,
            patience: patience.clone(),
        };
        zipped.require_bounded()?;
        Ok(Some(zipped))
    }

    /// Only plain and deflated files unpack to no more than is asked of them.
    fn require_bounded(&mut self) -> Result<(), Refusal> {
        for place in 0..self.archive.len() {
            let entry = self.archive.by_index_data(place);
            let entry = entry.map_err(|error| self.blame(&error))?;
            if !is_bounded(entry.compression()) {
                return Err(Refusal::Damaged);
            }
        }
        Ok(())
    }

    fn blame(&self, error: &ZipError) -> Refusal {
        self.patience.check().err().unwrap_or_else(|| {
            let kind = std::mem::discriminant(error);
            tracing::info!("a file of a ZIP upload can't be read: {kind:?}");
            Refusal::Damaged
        })
    }

    /// Refuses an archive that names a file twice.
    ///
    /// # Errors
    ///
    /// When it does.
    pub fn require_unique(&self) -> Result<(), Refusal> {
        if self.archive.has_duplicate_names() {
            Err(Refusal::Repeated)
        } else {
            Ok(())
        }
    }

    /// The names of its files, in order.
    ///
    /// # Errors
    ///
    /// When one can't be read.
    pub fn names(&self) -> Result<Vec<String>, Refusal> {
        let names = self.archive.file_names();
        names
            .map(|name| name.map(std::borrow::Cow::into_owned))
            .collect::<Result<_, _>>()
            .map_err(|error| self.blame(&error))
    }

    /// Unpacks the file at a place among the names, at most `most` bytes. Gives how many it was.
    ///
    /// # Errors
    ///
    /// When it is damaged, has a password, or is longer.
    pub fn unpack(
        &mut self,
        (place, to): (usize, &mut dyn io::Write),
        most: u64,
    ) -> Result<u64, Refusal> {
        let patience = self.patience.clone();
        let entry = match self.archive.by_index(place) {
            Ok(entry) => entry,
            Err(error) => {
                patience.check()?;
                let kind = std::mem::discriminant(&error);
                tracing::info!("a file of a ZIP upload can't be read: {kind:?}");
                return Err(Refusal::Damaged);
            }
        };
        if entry.size() > most {
            return Err(Refusal::TooLarge);
        }
        super::copy(&mut { entry }, to, (most, &patience))
    }
}

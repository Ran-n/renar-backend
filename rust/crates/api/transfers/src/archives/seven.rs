/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:57.931384
+ Revised: 	2026/12/25 19:45:11.753295
*/

//! 7z archives, the form of Renar's own exports.
//!
//! What a decoder needs in memory is decided before any is made: each block of files may go
//! through one decoder with a dictionary and one filter, and nothing else. The crate's own limit
//! counts the dictionaries of a whole chain, and one of many coders could ask for several times
//! what the server has.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sevenz_rust2::{Archive, ArchiveEntry, Block, BlockDecoder, EncoderMethod, Error, Password};

use super::copy;
use super::patience::{Patience, Watched};
use crate::limits::{DECODER_KIB, LONGEST_HEADER, MOST_ENTRIES, MOST_UNPACKED};
use crate::refusal::{Refusal, disk};

const SIGNATURE: &[u8] = b"7z\xbc\xaf\x27\x1c";
/// The archive's first 32 bytes; how long its list of files is comes 20 in.
const START: usize = 32;

/// An archive whose list of files was read.
pub struct Seven {
    file: Watched<File>,
    archive: Archive,
    patience: Patience,
}

/// What a failure of the crate comes from.
fn blame(error: &Error, patience: &Patience) -> Refusal {
    if let Err(late) = patience.check() {
        return late;
    }
    match error {
        Error::MaxMemLimited { .. } | Error::EntryLimitExceeded { .. } => Refusal::TooLarge,
        // Its text may quote a file's name, which is the uploader's own.
        _ => {
            let kind = std::mem::discriminant(error);
            tracing::info!("a 7z upload can't be read: {kind:?}");
            Refusal::Damaged
        }
    }
}

/// Whether a block goes through nothing but one decoder and one filter.
fn is_plain(block: &Block) -> bool {
    let methods: Vec<&[u8]> = block
        .coders
        .iter()
        .map(sevenz_rust2::Coder::encoder_method_id)
        .collect();
    let has = |id: &[u8]| methods.iter().filter(|method| **method == id).count();
    let decoders = has(EncoderMethod::ID_LZMA) + has(EncoderMethod::ID_LZMA2);
    let filters = has(EncoderMethod::ID_BCJ_X86);
    let copies = has(EncoderMethod::ID_COPY);
    methods.len() <= 2 && decoders <= 1 && decoders + filters + copies == methods.len()
}

/// Refuses an archive by the first bytes of it: one whose list of files is too long to be read,
/// or that says nothing of where it is, which would have the whole file searched for it.
fn check_start(file: &mut File) -> Result<bool, Refusal> {
    let mut start = Vec::with_capacity(START);
    let read = file.take(32).read_to_end(&mut start);
    read.map_err(disk("an upload can't be read"))?;
    if !start.starts_with(SIGNATURE) {
        return Ok(false);
    }
    let length = start.get(20..28).and_then(|eight| eight.try_into().ok());
    match length.map(u64::from_le_bytes) {
        None | Some(0) => Err(Refusal::Damaged),
        Some(length) if length > LONGEST_HEADER => Err(Refusal::TooLarge),
        Some(_) => Ok(true),
    }
}

impl Seven {
    /// Opens an upload. None when it isn't a 7z archive.
    ///
    /// # Errors
    ///
    /// When it is one that can't be read, or that is too large.
    pub fn open(path: &Path, patience: &Patience) -> Result<Option<Self>, Refusal> {
        let mut file = File::open(path).map_err(disk("an upload can't be opened"))?;
        if !check_start(&mut file)? {
            return Ok(None);
        }
        let begun = file.seek(SeekFrom::Start(0));
        begun.map_err(disk("an upload can't be read"))?;
        let mut file = Watched::new(file, patience.clone());
        let read = Archive::read_with_memory_limit(&mut file, &Password::empty(), DECODER_KIB);
        let archive = read.map_err(|error| blame(&error, patience))?;
        if archive.files.len() > MOST_ENTRIES {
            return Err(Refusal::TooLarge);
        }
        Ok(Some(Self {
            file,
            archive,
            patience: patience.clone(),
        }))
    }

    /// Whether it lists a file of this name.
    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.archive.files.iter().any(|entry| entry.name() == name)
    }

    /// Refuses it by what it says it holds.
    fn check(&self, (wanted, most): (&HashMap<String, PathBuf>, u64)) -> Result<(), Refusal> {
        let files = &self.archive.files;
        let names: HashSet<&str> = files.iter().map(ArchiveEntry::name).collect();
        if names.len() < files.len() {
            return Err(Refusal::Repeated);
        }
        let sum = |total: u64, entry: &ArchiveEntry| total.saturating_add(entry.size());
        let all = files.iter().fold(0, sum);
        let read = files
            .iter()
            .filter(|entry| wanted.contains_key(entry.name()));
        if all > MOST_UNPACKED || read.fold(0, sum) > most {
            return Err(Refusal::TooLarge);
        }
        if self.archive.blocks.iter().all(is_plain) {
            Ok(())
        } else {
            tracing::info!("a 7z upload is packed in a way no export of Renar's is");
            Err(Refusal::Damaged)
        }
    }

    /// The names wanted in each block that has any.
    fn wanted_blocks(&self, wanted: &HashMap<String, PathBuf>) -> Vec<(usize, usize)> {
        let mut counts = vec![0_usize; self.archive.blocks.len()];
        let places = self.archive.stream_map.file_block_index.iter();
        for (entry, block) in self.archive.files.iter().zip(places) {
            let count = block.and_then(|block| counts.get_mut(block));
            if let Some(count) = count.filter(|_| wanted.contains_key(entry.name())) {
                *count += 1;
            }
        }
        let blocks = counts.into_iter().enumerate();
        blocks.filter(|(_, count)| *count > 0).collect()
    }

    /// Unpacks the files of these names, each to its place, at most `most` bytes together. Notes
    /// in `found` the names of those that are there whole.
    ///
    /// # Errors
    ///
    /// When it can't be read, is too large or names a file twice. What was found until then is
    /// whole all the same.
    pub fn unpack(
        &mut self,
        (wanted, most): (&HashMap<String, PathBuf>, u64),
        found: &mut HashSet<String>,
    ) -> Result<(), Refusal> {
        self.check((wanted, most))?;
        self.empty_files(wanted, found)?;
        let mut left = most;
        for (block, count) in self.wanted_blocks(wanted) {
            let mut unpacking = Unpacking {
                wanted,
                patience: &self.patience,
                found: &mut *found,
                left: &mut left,
                to_find: count,
                refusal: None,
            };
            let password = Password::empty();
            let decoder = BlockDecoder::new_with_memory_limit(
                1,
                DECODER_KIB,
                block,
                &self.archive,
                &password,
                &mut self.file,
            );
            let read =
                decoder.for_each_entries(&mut |entry, bytes| Ok(unpacking.entry(entry, bytes)));
            if let Some(refusal) = unpacking.refusal.take() {
                return Err(refusal);
            }
            read.map_err(|error| blame(&error, &self.patience))?;
        }
        Ok(())
    }

    /// Makes the wanted files that have nothing in them: no block has those.
    fn empty_files(
        &self,
        wanted: &HashMap<String, PathBuf>,
        found: &mut HashSet<String>,
    ) -> Result<(), Refusal> {
        for entry in &self.archive.files {
            let place = wanted.get(entry.name());
            if let Some(place) = place.filter(|_| !entry.has_stream() && !entry.is_directory()) {
                File::create(place).map_err(disk("a file can't be unpacked"))?;
                found.insert(entry.name().to_owned());
            }
        }
        Ok(())
    }
}

/// One block while it is read.
struct Unpacking<'a> {
    wanted: &'a HashMap<String, PathBuf>,
    patience: &'a Patience,
    found: &'a mut HashSet<String>,
    left: &'a mut u64,
    /// How many wanted files are still to come: nothing after the last one is unpacked.
    to_find: usize,
    refusal: Option<Refusal>,
}

impl Unpacking<'_> {
    /// Copies one file, or passes over it. Whether to go on.
    fn entry(&mut self, entry: &ArchiveEntry, bytes: &mut dyn Read) -> bool {
        if !entry.has_stream() {
            return true;
        }
        match self.copied(entry, bytes) {
            Ok(()) => self.to_find > 0,
            Err(refusal) => {
                self.refusal = Some(refusal);
                false
            }
        }
    }

    fn copied(&mut self, entry: &ArchiveEntry, bytes: &mut dyn Read) -> Result<(), Refusal> {
        let Some(place) = self.wanted.get(entry.name()) else {
            let passed = copy(bytes, &mut io::sink(), (MOST_UNPACKED, self.patience));
            return passed.map(|_| ());
        };
        let mut file = File::create(place).map_err(disk("a file can't be unpacked"))?;
        *self.left -= copy(bytes, &mut file, (*self.left, self.patience))?;
        self.found.insert(entry.name().to_owned());
        self.to_find -= 1;
        Ok(())
    }
}

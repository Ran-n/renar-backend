/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.803993
+ Revised: 	2026/12/28 15:01:07.974128
*/

//! The folder of pictures. A file's name is the BLAKE3 hash of its bytes, so the same picture is
//! kept once, and `images/3f/a2/3fa29c….jpg` keeps any one folder from growing without end.

use std::fs::File;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::{fs, io};

use renar_platform_updates::{make_folder, put_in_place};

use crate::Listing;

/// The name a picture's bytes give it.
#[must_use]
pub fn hash_of(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// The folder. Its calls wait for the disk: make them off the async threads.
#[derive(Debug, Clone)]
pub struct Pictures {
    root: PathBuf,
}

impl Pictures {
    /// The pictures of a media folder, which needn't exist yet.
    #[must_use]
    pub fn new(media: &Path) -> Self {
        Self {
            root: media.join("images"),
        }
    }

    /// Where a picture is. The hash must be one: 64 hexadecimal digits.
    #[must_use]
    pub fn path(&self, hash: &str) -> PathBuf {
        let (first, second) = (hash.get(..2), hash.get(2..4));
        self.root
            .join(first.unwrap_or_default())
            .join(second.unwrap_or_default())
            .join(format!("{hash}.jpg"))
    }

    /// Whether a whole file of these bytes is there. One of another size is a write cut short.
    fn holds(path: &Path, bytes: &[u8]) -> bool {
        fs::metadata(path).is_ok_and(|file| {
            file.is_file() && usize::try_from(file.len()).is_ok_and(|size| size == bytes.len())
        })
    }

    /// Keeps a picture and gives its hash.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn store(&self, bytes: &[u8]) -> io::Result<String> {
        let hash = hash_of(bytes);
        let path = self.path(&hash);
        if Self::holds(&path, bytes) {
            return Ok(hash);
        }
        let written = write_beside(&path, bytes).or_else(|error| match error.kind() {
            // `delete` takes an empty folder away, maybe between making it and writing in it.
            ErrorKind::NotFound => write_beside(&path, bytes),
            // Windows doesn't replace a file being read: another request stored the same bytes.
            ErrorKind::PermissionDenied if Self::holds(&path, bytes) => Ok(()),
            _ => Err(error),
        });
        written.map(|()| hash)
    }

    /// Every picture that is there, a part at a time.
    #[must_use]
    pub fn listing(&self) -> Listing {
        Listing::of(&self.root)
    }

    /// How many bytes the disk of the folder still has room for.
    ///
    /// # Errors
    ///
    /// When it can't be told.
    pub fn free_space(&self) -> io::Result<u64> {
        // The folder itself is made with the first picture.
        let there = self.root.ancestors().find(|folder| folder.is_dir());
        fs4::available_space(there.unwrap_or(Path::new(".")))
    }

    /// Takes a picture away, and the folders it leaves empty. A failure is logged: the file is
    /// left over and hurts nobody.
    pub fn delete(&self, hash: &str) {
        let path = self.path(hash);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return,
            Err(error) => {
                let path = path.display();
                tracing::error!("the picture {path} can't be deleted and is left behind: {error}");
                return;
            }
        }
        for folder in path.ancestors().skip(1).take(2) {
            // Only an empty one goes.
            if fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
}

/// Writes a file down to the disk. A power cut would leave an empty one else, whose row says it is there.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Writes next to the place, then renames: nobody ever sees half a picture, and a power cut loses none.
fn write_beside(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    make_folder(folder)?;
    let part = folder.join(format!(".{:032x}.part", rand::random::<u128>()));
    let written = write_whole(&part, bytes).and_then(|()| put_in_place(&part, path));
    if written.is_err() {
        // The first failure is the one that counts.
        drop(fs::remove_file(&part));
    }
    written
}

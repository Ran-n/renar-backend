/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 06:30:08.942575
+ Revised: 	2026/12/28 06:30:08.942575
*/

//! Going through the folder of pictures, for the daily look at what was left behind. Which of them are
//! still wanted, only the database knows.

use std::ffi::OsStr;
use std::fs::{self, DirEntry, ReadDir};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How deep the pictures are: `3f/a2/3fa29c….jpg`.
const DEPTH: usize = 3;
const HASH_CHARS: usize = 64;
/// A picture is written in a moment. A piece this old is of a server that was stopped meanwhile.
const PIECES_KEPT: Duration = Duration::from_hours(24);

/// How far a walk through the folder is. It reads only as much as it is asked for, and waits for the
/// disk: ask it off the async threads.
#[derive(Debug)]
pub struct Listing {
    root: PathBuf,
    /// The folder being read, on top of those it is in.
    open: Vec<ReadDir>,
}

impl Listing {
    /// One that begins at a folder of pictures, which needn't exist.
    pub(crate) fn of(root: &Path) -> Self {
        let mut listing = Self {
            root: root.to_owned(),
            open: Vec::new(),
        };
        listing.enter(root);
        listing
    }

    /// The hashes of the next pictures, at most so many; none at the end. Pieces of pictures that were
    /// never finished are deleted on the way.
    pub fn next(&mut self, most: usize) -> Vec<String> {
        let mut found = Vec::new();
        while found.len() < most
            && let Some(folder) = self.open.last_mut()
        {
            match folder.next() {
                None => drop(self.open.pop()),
                Some(Ok(entry)) => found.extend(self.look_at(&entry)),
                Some(Err(error)) => note(&self.root, &error),
            }
        }
        found
    }

    /// The hash, if it is a picture. A folder is read next.
    fn look_at(&mut self, entry: &DirEntry) -> Option<String> {
        let path = entry.path();
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if self.open.len() < DEPTH {
            if is_folder {
                self.enter(&path);
            }
            return None;
        }
        if is_folder {
            return None;
        }
        if is_piece(&path) {
            drop_old_piece(&path);
            return None;
        }
        hash_in(&path)
    }

    fn enter(&mut self, folder: &Path) {
        match fs::read_dir(folder) {
            Ok(read) => self.open.push(read),
            Err(error) => note(folder, &error),
        }
    }
}

/// An empty folder goes with its last picture, maybe right now.
fn note(folder: &Path, error: &io::Error) {
    if error.kind() != ErrorKind::NotFound {
        let folder = folder.display();
        tracing::error!("the pictures in {folder} can't be listed: {error}");
    }
}

/// The hash a picture is named by, when it is where that hash belongs.
fn hash_in(path: &Path) -> Option<String> {
    let hash = path.file_stem()?.to_str()?;
    let is_digit = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    let is_hash = hash.len() == HASH_CHARS && hash.bytes().all(is_digit);
    let is_picture = is_hash && path.extension() == Some(OsStr::new("jpg"));
    let mut above = path.ancestors().skip(1).map(Path::file_name);
    let (second, first) = (above.next()??, above.next()??);
    let is_home = is_picture && first == &hash[..2] && second == &hash[2..4];
    is_home.then(|| hash.to_owned())
}

fn is_piece(path: &Path) -> bool {
    let name = path.file_name().and_then(OsStr::to_str);
    name.is_some_and(|name| name.starts_with('.')) && path.extension() == Some(OsStr::new("part"))
}

fn drop_old_piece(path: &Path) {
    let written = fs::metadata(path).and_then(|file| file.modified());
    let is_old = written.is_ok_and(|written| written.elapsed().is_ok_and(|age| age >= PIECES_KEPT));
    if is_old && let Err(error) = fs::remove_file(path) {
        let path = path.display();
        tracing::error!("the piece of a picture {path} is left behind: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::time::SystemTime;

    use super::*;
    use crate::Pictures;

    #[test]
    fn it_gives_every_picture_in_parts_and_nothing_else() {
        let media = std::env::temp_dir().join(format!("renar-listing-{:x}", rand::random::<u64>()));
        let pictures = Pictures::new(&media);
        assert!(pictures.listing().next(9).is_empty(), "no folder yet");
        let mut kept: Vec<String> = (0..5_u8)
            .map(|byte| pictures.store(&[byte]).expect("it is kept"))
            .collect();
        kept.sort();
        let folder = pictures.path(&kept[0]).parent().expect("one").to_owned();
        let (new, old) = (folder.join(".aa.part"), folder.join(".bb.part"));
        for stray in [&folder.join("notes.jpg"), &folder.join("a.txt"), &new, &old] {
            fs::write(stray, b"x").expect("it is written");
        }
        // A picture's name in a folder of another.
        let elsewhere = folder.join(format!("{}.jpg", "f".repeat(64)));
        fs::write(elsewhere, b"x").expect("it is written");
        let long_ago = SystemTime::now() - 2 * PIECES_KEPT;
        let file = File::options().write(true).open(&old).expect("a file");
        file.set_modified(long_ago).expect("it is older");
        drop(file);
        let mut listing = pictures.listing();
        let parts: Vec<Vec<String>> = (0..4).map(|_| listing.next(2)).collect();
        let sizes: Vec<usize> = parts.iter().map(Vec::len).collect();
        assert_eq!(sizes, [2, 2, 1, 0]);
        let mut found = parts.concat();
        found.sort();
        assert_eq!(found, kept);
        assert!(new.exists() && !old.exists(), "only the old piece goes");
        fs::remove_dir_all(media).expect("the folder goes");
    }
}

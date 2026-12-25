/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.304600
+ Revised: 	2026/12/25 19:45:12.920315
*/

//! Folders for what an import unpacks and an export gathers: one of its own for each, gone when it
//! ends.

use std::path::{Path, PathBuf};
use std::{fs, io};

/// A folder that is deleted with everything in it when this is dropped.
#[derive(Debug)]
pub struct Scratch(PathBuf);

/// The folder of them all, inside the media folder. Nothing in it is ever served.
fn root(media: &Path) -> PathBuf {
    media.join("transfers")
}

/// Deletes what a server that was killed left behind. Called before the server answers anyone, so nothing
/// in there is in use.
pub fn sweep(media: &Path) {
    let root = root(media);
    match fs::remove_dir_all(&root) {
        Ok(()) => tracing::warn!("what interrupted imports and exports left behind was deleted"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tracing::error!("{} can't be cleared: {error}", root.display()),
    }
}

impl Scratch {
    /// Makes one.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn new(media: &Path) -> io::Result<Self> {
        let folder = root(media).join(format!("{:032x}", rand::random::<u128>()));
        fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }

    /// The path of a file in it. The names are the server's own, never those of an archive.
    #[must_use]
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::error!("{} stays behind: {error}", self.0.display());
        }
    }
}

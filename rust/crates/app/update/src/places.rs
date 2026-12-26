/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:39:35.168631
+ Revised: 	2026/12/26 01:58:45.030024
*/

//! Where the updater's files are, and whether nobody else can change them.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use renar_platform_updates::{Updates, put_in_place};

use crate::journal::Journal;

/// Why the updater did nothing at all, not even say so in its status.
#[derive(Debug, thiserror::Error)]
pub enum NotBegun {
    /// Another one is at work.
    #[error("another update is under way")]
    Busy,
    /// Somebody else could change what it relies on.
    #[error("{0} must belong to the account that updates, and nobody else may write there")]
    Exposed(PathBuf),
    /// The disk refuses.
    #[error("{0}: {1}")]
    Disk(PathBuf, #[source] io::Error),
}

/// The installed program with what is beside it, and the updater's folder.
#[derive(Debug, Clone)]
pub struct Places {
    /// The installed program.
    pub program: PathBuf,
    /// The updater's folder.
    pub updates: Updates,
}

/// Held for as long as an update takes. The system lets go of it when the updater dies.
#[derive(Debug)]
pub struct Lock(#[expect(dead_code, reason = "it is held, not used")] File);

fn beside(program: &Path, end: &str) -> PathBuf {
    program.with_added_extension(end)
}

impl Places {
    /// The new program, before it takes the installed one's place.
    #[must_use]
    pub fn new_program(&self) -> PathBuf {
        beside(&self.program, "new")
    }

    /// The program from before the last update.
    #[must_use]
    pub fn old_program(&self) -> PathBuf {
        beside(&self.program, "old")
    }

    /// The folder of the installed program.
    #[must_use]
    pub fn program_folder(&self) -> &Path {
        self.program.parent().unwrap_or(&self.program)
    }

    /// The updates' journal.
    #[must_use]
    pub fn journal(&self) -> PathBuf {
        self.updates.folder().join("journal.json")
    }

    /// The list of what a restore wants, for the account that runs it.
    #[must_use]
    pub fn list(&self) -> PathBuf {
        self.updates.folder().join("restore.list")
    }

    /// Where the database is kept as it was before each update.
    #[must_use]
    pub fn backups(&self) -> PathBuf {
        self.updates.folder().join("backups")
    }

    /// Makes sure that this is the only updater at work, and that nobody else can change its files.
    ///
    /// # Errors
    ///
    /// [`NotBegun`].
    pub fn lock(&self) -> Result<Lock, NotBegun> {
        let backups = self.backups();
        only_ours(&self.program)?;
        only_ours(self.updates.folder())?;
        make_private(&backups).map_err(|error| NotBegun::Disk(backups.clone(), error))?;
        only_ours(&backups)?;
        let path = self.updates.folder().join("lock");
        let disk = |error| NotBegun::Disk(path.clone(), error);
        let mut options = File::options();
        options.write(true).create(true).truncate(false);
        let file = options.open(&path).map_err(disk)?;
        close_to_others(&file).map_err(disk)?;
        match file.try_lock() {
            Ok(()) => Ok(Lock(file)),
            Err(TryLockError::WouldBlock) => Err(NotBegun::Busy),
            Err(TryLockError::Error(error)) => Err(disk(error)),
        }
    }

    /// The update that was cut off, if one was.
    ///
    /// # Errors
    ///
    /// When its journal can't be read.
    pub fn unfinished(&self) -> Result<Option<Journal>, NotBegun> {
        let file = self.journal();
        Journal::read(&file).map_err(|error| NotBegun::Disk(file, error))
    }

    /// Keeps a copy of the installed program.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn keep_old(&self) -> io::Result<()> {
        copy_whole(&self.program, &self.old_program())
    }

    /// Puts the program from before back in its place.
    ///
    /// # Errors
    ///
    /// When the disk refuses.
    pub fn put_old_back(&self) -> io::Result<()> {
        copy_whole(&self.old_program(), &self.program)
    }

    /// Puts the new program in the place of the installed one.
    ///
    /// # Errors
    ///
    /// When the disk refuses; the installed one stays then.
    pub fn put_new_in(&self) -> io::Result<()> {
        put_in_place(&self.new_program(), &self.program)
    }

    /// Deletes a new program that isn't going to be installed.
    pub fn drop_new(&self) {
        remove(&self.new_program());
    }
}

/// Deletes a file that may not be there. When it can't, it only takes room.
pub fn remove(file: &Path) {
    if let Err(error) = fs::remove_file(file)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::error!("{} can't be deleted: {error}", file.display());
    }
}

/// Copies a file, with who may do what with it. Its place never holds a half.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let part = to.with_added_extension("part");
    fs::copy(from, &part)?;
    File::options().write(true).open(&part)?.sync_all()?;
    put_in_place(&part, to)
}

/// The BLAKE3 hash of a file.
pub fn hash(file: &Path) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(File::open(file)?)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Lets a downloaded program be run, once its signature is checked.
#[cfg(unix)]
pub fn let_run(program: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(program, fs::Permissions::from_mode(0o755))
}

/// Elsewhere every file can be run.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
pub const fn let_run(_program: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn make_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn make_private(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

#[cfg(unix)]
fn close_to_others(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn close_to_others(_file: &File) -> io::Result<()> {
    Ok(())
}

/// Which of the places the updater relies on is looked at.
#[cfg(any(unix, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The place itself.
    Itself,
    /// A folder above it.
    Above,
}

/// Whether an account besides root and the updater's (`me`) could change what is there, by its
/// `owner` and `mode`. In a shared folder such as `/tmp`, only owners may delete, so what is ours
/// in it stays.
#[cfg(any(unix, test))]
const fn is_exposed(part: Part, me: u32, (owner, mode): (u32, u32)) -> bool {
    /// Whether the group or everyone may write, and whether only owners may delete.
    const WRITABLE: u32 = 0o022;
    const STICKY: u32 = 0o1000;
    let is_shared = matches!(part, Part::Above) && mode & STICKY != 0;
    (owner != 0 && owner != me) || (mode & WRITABLE != 0 && !is_shared)
}

/// Refuses a place that another account could change: itself, or any folder above it. An updater
/// that is root would otherwise install, or write over, whatever that account likes.
#[cfg(unix)]
fn only_ours(place: &Path) -> Result<(), NotBegun> {
    use std::os::unix::fs::MetadataExt;
    let disk = |path: &Path| {
        let path = path.to_owned();
        |error| NotBegun::Disk(path, error)
    };
    let me = Path::new("/proc/self");
    let me = fs::metadata(me).map_err(disk(me))?.uid();
    let real = fs::canonicalize(place).map_err(disk(place))?;
    for path in real.ancestors() {
        let about = fs::metadata(path).map_err(disk(path))?;
        let part = if path == real {
            Part::Itself
        } else {
            Part::Above
        };
        if is_exposed(part, me, (about.uid(), about.mode())) {
            return Err(NotBegun::Exposed(path.to_owned()));
        }
    }
    Ok(())
}

/// Elsewhere there are no such rights to look at, and no server is run for others.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn only_ours(_place: &Path) -> Result<(), NotBegun> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_root_and_the_updater_may_be_able_to_change_a_place() {
        const SERVER: u32 = 998;
        for part in [Part::Itself, Part::Above] {
            assert!(!is_exposed(part, 0, (0, 0o755)), "root's own");
            assert!(!is_exposed(part, 1000, (1000, 0o700)), "the updater's");
            assert!(is_exposed(part, 0, (SERVER, 0o700)), "the server's");
            assert!(is_exposed(part, 0, (0, 0o775)), "its group may write");
            assert!(is_exposed(part, 0, (0, 0o757)), "everyone may write");
        }
        assert!(!is_exposed(Part::Above, 0, (0, 0o1777)), "as /tmp");
        assert!(is_exposed(Part::Itself, 0, (0, 0o1777)));
        assert!(is_exposed(Part::Above, 0, (SERVER, 0o1777)));
    }
}

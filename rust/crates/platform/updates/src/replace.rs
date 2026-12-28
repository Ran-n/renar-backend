/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:29:27.189804
+ Revised: 	2026/12/28 15:01:08.101545
*/

//! Writing a file so that a power cut leaves the old one or the new one, never a half.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

/// Who may read a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readers {
    /// Every account of the computer.
    Everyone,
    /// Only the one that wrote it.
    Owner,
}

#[cfg(unix)]
fn let_read(file: &File, readers: Readers) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = match readers {
        Readers::Everyone => 0o644,
        Readers::Owner => 0o600,
    };
    file.set_permissions(fs::Permissions::from_mode(mode))
}

/// Elsewhere a file is read by whoever may read its folder.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn let_read(_file: &File, _readers: Readers) -> io::Result<()> {
    Ok(())
}

/// Makes a file that only its owner can open, in the place of any other. A folder can give new files
/// more rights than the process allows (a default ACL), but never more than are asked for here.
///
/// # Errors
///
/// When the disk refuses.
pub fn create_private(file: &Path) -> io::Result<File> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)
}

/// Makes sure that what was renamed in a folder stays so after a power cut.
#[cfg(unix)]
fn settle(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Elsewhere a folder can't be opened as a file.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn settle(_folder: &Path) -> io::Result<()> {
    Ok(())
}

/// Makes a folder and those above it that are missing, so that they stay after a power cut.
///
/// # Errors
///
/// When the disk refuses.
pub fn make_folder(folder: &Path) -> io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    let above = folder.parent().filter(|above| *above != Path::new(""));
    let above = above.unwrap_or(Path::new("."));
    make_folder(above)?;
    match fs::create_dir(folder) {
        // Somebody else made it meanwhile.
        Err(_) if folder.is_dir() => Ok(()),
        Err(error) => Err(error),
        Ok(()) => settle(above),
    }
}

/// Moves a file, which is on the disk already, to the place of another on the same disk.
///
/// # Errors
///
/// When the disk refuses; the other one is still there then.
pub fn put_in_place(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)?;
    settle(to.parent().unwrap_or(to))
}

/// Gives a file this content.
///
/// # Errors
///
/// When the disk refuses; the file is as it was then.
pub fn replace(file: &Path, content: &[u8], readers: Readers) -> io::Result<()> {
    let part = file.with_added_extension("part");
    let mut new = create_private(&part)?;
    new.write_all(content)?;
    let_read(&new, readers)?;
    new.sync_all()?;
    drop(new);
    put_in_place(&part, file)
}

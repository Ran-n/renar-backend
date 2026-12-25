/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.957596
+ Revised: 	2026/12/25 19:45:12.618916
*/

//! The pictures inside the archive, on their way to the disk and from there.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::archives::patience::in_turn;
use crate::archives::seven::Seven;
use crate::importing::Upload;
use crate::jobs::Imports;
use crate::limits::{MOST_PICTURE, MOST_UNPACKED};
use crate::refusal::Refusal;

/// Whether a name is that of a picture in an export: its hash.
pub fn is_archived(name: &str) -> bool {
    let hash = name
        .strip_prefix("images/")
        .and_then(|name| name.strip_suffix(".jpg"));
    let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    hash.is_some_and(|hash| hash.len() == 64 && hash.bytes().all(is_hex))
}

/// Takes pictures out of the archive. One that can't be read any further still gives those
/// before.
pub async fn unpack(
    imports: &Imports,
    (upload, files): (&Upload, HashMap<String, PathBuf>),
) -> Result<HashSet<String>, Refusal> {
    let path = upload.path.clone();
    in_turn(&imports.readers, move |patience| {
        let mut found = HashSet::new();
        let archive = Seven::open(&path, patience)?;
        let mut archive = archive.ok_or(Refusal::Damaged)?;
        match archive.unpack((&files, MOST_UNPACKED), &mut found) {
            Err(refusal @ (Refusal::Own(_) | Refusal::Stopping)) => Err(refusal),
            Err(refusal) => {
                let told = refusal.outcome();
                tracing::warn!("an import's pictures can't all be read: {told}");
                Ok(found)
            }
            Ok(()) => Ok(found),
        }
    })
    .await
}

/// Takes an unpacked picture off the disk. None when it is too long to be one: the archive's
/// uploader decides how long it is, and it would all be in memory.
pub fn read_picture(file: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let read = File::open(file)?
        .take(MOST_PICTURE + 1)
        .read_to_end(&mut bytes);
    drop(std::fs::remove_file(file));
    read?;
    Ok((u64::try_from(bytes.len()).is_ok_and(|size| size <= MOST_PICTURE)).then_some(bytes))
}

#[cfg(test)]
mod tests {
    use super::is_archived;

    #[test]
    fn only_a_hash_names_a_picture_of_the_archive() {
        let hash = "0123456789abcdef".repeat(4);
        assert!(is_archived(&format!("images/{hash}.jpg")));
        for name in [
            format!("images/{hash}.png"),
            format!("images/../{hash}.jpg"),
            format!("images/{}.jpg", hash.to_uppercase()),
            format!("images/{}.jpg", &hash[1..]),
            format!("/images/{hash}.jpg"),
            hash,
            String::new(),
        ] {
            assert!(!is_archived(&name), "{name}");
        }
    }
}

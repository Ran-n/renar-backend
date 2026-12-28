/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 09:24:21.364809
+ Revised: 	2026/12/28 09:32:43.532745
*/

//! Files on their way to becoming a release: what they are called, beside the releases they are
//! for, and what is left of them when a server was killed meanwhile.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, io};

use renar_api_shared::App;

/// Numbers the files, so two never share one.
static COUNT: AtomicU64 = AtomicU64::new(0);

/// Who writes such a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The panel, with what a form brings.
    Incoming,
    /// [`super::store_upload`], with what it is given.
    Upload,
}

impl Part {
    const ALL: [Self; 2] = [Self::Incoming, Self::Upload];

    /// How its name begins; the process and a number follow.
    const fn start(self) -> &'static str {
        match self {
            Self::Incoming => ".incoming-",
            Self::Upload => ".upload-",
        }
    }

    /// Where a new one goes, in a folder that is there.
    ///
    /// # Errors
    ///
    /// When the folder can't be made.
    pub async fn place(self, app: &App) -> io::Result<PathBuf> {
        let folder = folder(app);
        tokio::fs::create_dir_all(&folder).await?;
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let (start, process) = (self.start(), std::process::id());
        Ok(folder.join(format!("{start}{process}-{number}.part")))
    }
}

/// Where the releases are.
pub(super) fn folder(app: &App) -> PathBuf {
    app.settings.media_dir.join("app-releases")
}

/// Whether [`Part::place`] gives such names.
fn is_part(name: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let numbers = Part::ALL
        .iter()
        .find_map(|part| name.strip_prefix(part.start()));
    numbers
        .and_then(|numbers| numbers.strip_suffix(".part")?.split_once('-'))
        .is_some_and(|(process, number)| is_number(process) && is_number(number))
}

/// The parts in this folder.
fn left_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut left = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_part) && entry.file_type()?.is_file() {
            left.push(entry.path());
        }
    }
    Ok(left)
}

/// Deletes the parts that a server that was killed left behind, and nothing else. Called before the
/// server answers anyone, so none is in use.
pub fn sweep(app: &App) {
    let folder = folder(app);
    let left = match left_in(&folder) {
        Ok(left) => left,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            let shown = folder.display();
            tracing::error!("{shown} can't be searched for parts of uploads: {error}");
            return;
        }
    };
    for part in left {
        let shown = part.display();
        match fs::remove_file(&part) {
            Ok(()) => tracing::warn!("{shown}, left by an interrupted upload, was deleted"),
            Err(error) => tracing::error!("{shown}, left by an interrupted upload, stays: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_parts_are_parts() {
        for name in [".incoming-1-0.part", ".upload-4711-12.part"] {
            assert!(is_part(name), "{name}");
        }
        for name in [
            "0f3a.apk",
            ".upload-1-0.apk",
            ".upload-1.part",
            ".upload--0.part",
            ".upload-1-.part",
            ".upload-1-2-3.part",
            ".upload-x-0.part",
            ".other-1-0.part",
            "upload-1-0.part",
        ] {
            assert!(!is_part(name), "{name}");
        }
    }
}

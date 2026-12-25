/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:44:02.172835
+ Revised: 	2026/12/25 20:16:44.173382
*/

//! A file on its way in. It waits on the disk until the rest of the form is known to be right:
//! the fields may come after it, and it may be larger than the memory there is.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use renar_api_shared::{ApiError, App, Call, Place, Taken};
use tokio::fs::File;
use tokio::io::AsyncSeekExt;

/// Numbers the files, so two uploads never share one.
static COUNT: AtomicU64 = AtomicU64::new(0);

/// See the module. The file goes with it, also when the caller hangs up.
pub struct Incoming {
    file: Option<File>,
    path: PathBuf,
}

fn broken(error: &std::io::Error) -> ApiError {
    ApiError::Crash(format!("an upload can't wait on the disk: {error}"))
}

impl Incoming {
    pub async fn create(app: &App) -> Result<Self, ApiError> {
        let folder = app.settings.media_dir.join("app-releases");
        let made = tokio::fs::create_dir_all(&folder).await;
        made.map_err(|error| broken(&error))?;
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".incoming-{}-{number}.part", std::process::id()));
        let mut open = File::options();
        let open = open.read(true).write(true).create(true).truncate(true);
        let file = open.open(&path).await.map_err(|error| broken(&error))?;
        Ok(Self {
            file: Some(file),
            path,
        })
    }

    fn file(&mut self) -> Result<&mut File, ApiError> {
        let gone = || ApiError::Crash("an upload's file is closed".to_owned());
        self.file.as_mut().ok_or_else(gone)
    }

    /// Reads the form of a request, with its field `file` written down here.
    pub async fn take(&mut self, call: &mut Call) -> Result<Taken, ApiError> {
        let place = Place {
            texts: &["platform", "version", "notes", "signature", "file"],
            name: "file",
            file: self.file()?,
            room: &mut |_| Ok(()),
        };
        call.form_with_file(place).await
    }

    /// The file, to be read from its beginning.
    pub async fn rewound(&mut self) -> Result<&mut File, ApiError> {
        let file = self.file()?;
        file.rewind().await.map_err(|error| broken(&error))?;
        Ok(file)
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        // Windows removes no open file.
        drop(self.file.take());
        if let Err(error) = std::fs::remove_file(&self.path) {
            tracing::warn!("an upload's file {} stays: {error}", self.path.display());
        }
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.253965
+ Revised: 	2026/12/28 06:30:07.157014
*/

//! Keeping the pictures people send, and letting go of those nothing shows any more.

mod sweep;

pub use sweep::Swept;

use std::sync::Arc;

use renar_platform_database::Work;
use renar_platform_pictures::{Crop, Fit, PictureError, hash_of, normal_jpeg};

use axum::http::StatusCode;
use data_encoding::BASE64;

use crate::body_limit::COME_BACK_S;
use crate::{ApiError, App};

/// An uploaded picture, as a body carries it.
pub struct Upload {
    /// Its bytes in base 64. Python's reader passes over every other character.
    pub base64: String,
    /// The part to keep.
    pub crop: Option<Crop>,
    /// The most it is kept at.
    pub fit: Fit,
}

fn unreadable() -> ApiError {
    let reason = "Could not read that image file";
    ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, reason)
}

/// The bytes of a base 64 text, read as loosely as Python does: other characters don't count,
/// and nothing after the padding does. A letter outside ASCII is refused, as there.
fn decoded(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() {
        return None;
    }
    let is_letter = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/');
    let mut letters: Vec<u8> = Vec::with_capacity(text.len());
    let mut padding = 0;
    for byte in text.bytes() {
        if is_letter(&byte) {
            padding = 0;
            letters.push(byte);
        } else if byte == b'=' && letters.len() % 4 >= 2 {
            padding += 1;
            if letters.len() % 4 + padding == 4 {
                letters.extend(std::iter::repeat_n(b'=', padding));
                break;
            }
        }
    }
    BASE64.decode(&letters).ok()
}

/// Runs something slow away from the threads that answer requests.
///
/// # Errors
///
/// When it ends early, which is a bug.
pub async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|error| ApiError::Crash(format!("work on the side ended early: {error}")))
}

impl App {
    /// Runs work that decodes a picture, which takes much memory: only so much of it is done at
    /// once, and the rest waits its turn. Hold no connection of the database meanwhile.
    ///
    /// # Errors
    ///
    /// When it ends early, which is a bug.
    pub async fn decode<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ApiError> {
        let room = Arc::clone(&self.decoding).acquire_owned().await;
        let room = room.map_err(|error| ApiError::Crash(error.to_string()))?;
        // The room goes along: the work goes on when whoever waits for it is gone.
        let work = move || {
            let done = work();
            drop(room);
            done
        };
        aside(work).await
    }

    /// The same for a request of an account. Each that waits keeps its picture in memory, so only a
    /// few do, and fewer of one account.
    ///
    /// # Errors
    ///
    /// When too many wait.
    pub async fn decode_for<T: Send + 'static>(
        &self,
        user_id: i32,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ApiError> {
        let place = self.undecoded.take(user_id).ok_or_else(|| {
            tracing::warn!("a picture of account {user_id} is refused: too many wait");
            ApiError::Busy(COME_BACK_S)
        })?;
        let work = move || {
            let done = work();
            drop(place);
            done
        };
        self.decode(work).await
    }

    /// The JPEG to keep of a picture an account sent. Hold no connection of the database meanwhile.
    ///
    /// # Errors
    ///
    /// When it isn't a picture that can be used, or too many wait.
    pub async fn read_upload(&self, user_id: i32, upload: Upload) -> Result<Vec<u8>, ApiError> {
        let read = move || {
            let raw = decoded(&upload.base64).ok_or_else(unreadable)?;
            normal_jpeg(&raw, upload.fit, upload.crop).map_err(|problem| match problem {
                PictureError::TooLarge => {
                    ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, "That image is too large")
                }
                PictureError::Unreadable => unreadable(),
            })
        };
        self.decode_for(user_id, read).await?
    }

    /// Keeps a picture and gives its row, to be hung up in the same transaction. `source` is
    /// where it was fetched from.
    ///
    /// # Errors
    ///
    /// When the disk or the database fails.
    pub async fn keep_picture(
        &self,
        work: &mut Work,
        (bytes, source): (Vec<u8>, Option<&str>),
    ) -> Result<i32, ApiError> {
        let hash = hash_of(&bytes);
        let size = i32::try_from(bytes.len())
            .map_err(|_| ApiError::Crash("a picture of over 2 GB".to_owned()))?;
        work.hold_picture(&hash).await?;
        let pictures = self.pictures.clone();
        aside(move || pictures.store(&bytes))
            .await?
            .map_err(|error| ApiError::Crash(format!("a picture can't be stored: {error}")))?;
        Ok(work.picture_row((&hash, size), source).await?)
    }

    /// Lets go of pictures that were taken down, unless they hang somewhere else. Call it once
    /// that change is committed. It goes on when whoever waits for it hangs up. A failure is only
    /// logged: a picture is left over, until [`App::sweep_pictures`] finds it. Gives how many went.
    pub async fn drop_pictures(&self, ids: impl IntoIterator<Item = i32>) -> usize {
        let ids: Vec<i32> = ids.into_iter().collect();
        if ids.is_empty() {
            return 0;
        }
        let app = self.clone();
        let drop_all = async move {
            let mut gone = 0;
            for id in ids {
                match app.drop_picture(id).await {
                    Ok(is_gone) => gone += usize::from(is_gone),
                    Err(error) => tracing::error!("picture {id} may be left over: {error:?}"),
                }
            }
            gone
        };
        self.to_the_end(drop_all).await
    }

    async fn drop_picture(&self, id: i32) -> Result<bool, ApiError> {
        let Some(gone) = self.database.unhang_picture(id).await? else {
            return Ok(false);
        };
        let (pictures, hash) = (self.pictures.clone(), gone.hash.clone());
        aside(move || pictures.delete(&hash)).await?;
        gone.release().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::decoded;

    /// What Python's `b64decode` gives for the same texts.
    #[test]
    fn base_64_is_read_as_loosely_as_python_reads_it() {
        let read = |text| decoded(text).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        for (text, bytes) in [
            ("YWJj", Some("abc")),
            ("YW\nJj!", Some("abc")),
            ("YWI=", Some("ab")),
            ("YWI=YWJj", Some("ab")),
            ("YQ==", Some("a")),
            ("", Some("")),
            ("YWI", None),
            ("Y", None),
            ("YQ=", None),
            ("@@@", Some("")),
            ("YWJjé", None),
        ] {
            assert_eq!(read(text).as_deref(), bytes, "{text:?}");
        }
    }
}

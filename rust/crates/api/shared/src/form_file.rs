/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:57.418432
+ Revised: 	2026/12/25 19:45:11.603499
*/

//! A form with a large file in it, which goes to the disk as it comes in: the server has less
//! memory than one such file may take.

use std::collections::HashMap;
use std::sync::PoisonError;

use axum::body::Bytes;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use http_body_util::{BodyDataStream, LengthLimitError, Limited};
use multer::{Field, Multipart};
use tokio::fs::File;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::asked::TOO_LARGE;
use crate::form::NO_BOUNDARY;
use crate::paced::{Kept, Paced};
use crate::{ApiError, Call, Fields};

/// The most a text field holds, and the most parts there may be: those of the Python server.
const LONGEST_TEXT: usize = 1024 * 1024;
const MOST_PARTS: usize = 1000;
/// The most a form of another kind may take.
const LONGEST_PLAIN: usize = 20 * 1024 * 1024;
const TEXT_TOO_LONG: &str = "Part exceeded maximum size of 1024KB.";
const TOO_MANY_PARTS: &str = "Too many fields. Maximum number of fields is 1000.";

/// What a form had beside the bytes of its file.
pub struct Taken {
    /// Its text fields.
    pub fields: Fields,
    /// How long the file is. None when there was none of that name.
    pub file_size: Option<u64>,
}

/// What is wanted of a form and where its file goes: who is asked before each piece of so many
/// bytes is written.
pub struct Place<'a> {
    /// The text fields that are read. Any other is only looked at for its length: there is room
    /// in a form this long for more of them than fit in memory.
    pub texts: &'static [&'static str],
    /// The name of the file's field.
    pub name: &'static str,
    /// The file on the disk, empty.
    pub file: &'a mut File,
    /// Refuses the upload when there is no room for more.
    pub room: &'a mut (dyn FnMut(u64) -> Result<(), ApiError> + Send),
}

const fn refused(reason: &'static str) -> ApiError {
    ApiError::Refused(StatusCode::BAD_REQUEST, reason)
}

/// Whether the body was longer than it may be, somewhere among an error's causes.
fn is_too_long(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.is::<LengthLimitError>() {
            return true;
        }
        cause = error.source();
    }
    false
}

fn broken(error: &multer::Error) -> ApiError {
    let is_too_long = match error {
        multer::Error::StreamReadFailed(cause) => is_too_long(&**cause),
        _ => false,
    };
    if is_too_long {
        return ApiError::Refused(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    tracing::info!("a form with a file can't be read: {error}");
    refused(crate::json::UNREADABLE)
}

fn unwritten(error: &std::io::Error) -> ApiError {
    ApiError::Crash(format!("an upload can't be written down: {error}"))
}

/// A part while it comes in.
struct Part<'a> {
    field: Field<'a>,
    kept: &'a Kept,
}

impl Part<'_> {
    async fn next(&mut self) -> Result<Option<Bytes>, ApiError> {
        let piece = self.field.chunk().await.map_err(|error| broken(&error))?;
        self.kept.is_out();
        Ok(piece)
    }

    async fn text(mut self) -> Result<String, ApiError> {
        let mut text = Vec::new();
        while let Some(piece) = self.next().await? {
            if text.len() + piece.len() > LONGEST_TEXT {
                return Err(refused(TEXT_TOO_LONG));
            }
            text.extend_from_slice(&piece);
        }
        Ok(String::from_utf8_lossy(&text).into_owned())
    }

    async fn pass_over(mut self) -> Result<(), ApiError> {
        while self.next().await?.is_some() {}
        Ok(())
    }
}

impl Place<'_> {
    /// Keeps a part, if it is one of those wanted.
    async fn take(
        &mut self,
        part: Part<'_>,
        (texts, file_size): (&mut HashMap<String, String>, &mut Option<u64>),
    ) -> Result<(), ApiError> {
        let name = part.field.name().unwrap_or_default().to_owned();
        if part.field.file_name().is_none() {
            let text = part.text().await?;
            texts.extend(self.texts.contains(&&*name).then_some((name, text)));
        } else if name == self.name {
            *file_size = Some(self.write(part).await?);
        } else {
            part.pass_over().await?;
        }
        Ok(())
    }

    /// Writes a file down, in the place of one of the same name before it.
    async fn write(&mut self, mut part: Part<'_>) -> Result<u64, ApiError> {
        let emptied = self.file.set_len(0).await;
        emptied.map_err(|error| unwritten(&error))?;
        let begun = self.file.rewind().await;
        begun.map_err(|error| unwritten(&error))?;
        let mut size = 0_u64;
        while let Some(piece) = part.next().await? {
            let length = u64::try_from(piece.len()).unwrap_or(u64::MAX);
            (self.room)(length)?;
            let written = self.file.write_all(&piece).await;
            written.map_err(|error| unwritten(&error))?;
            size = size.saturating_add(length);
        }
        let kept = self.file.flush().await;
        kept.map_err(|error| unwritten(&error))?;
        Ok(size)
    }
}

impl Call {
    /// The form of the body, its file written to the disk. Other files in it are passed over.
    ///
    /// # Errors
    ///
    /// When it is too long, there is no room for it, or its parts can't be told apart.
    pub async fn form_with_file(&mut self, mut place: Place<'_>) -> Result<Taken, ApiError> {
        let content_type = self.asked.header(CONTENT_TYPE).unwrap_or_default();
        let kind = content_type.split(';').next().unwrap_or_default().trim();
        if !kind.eq_ignore_ascii_case("multipart/form-data") {
            // This one is read whole, and has no file.
            self.limit = self.limit.min(LONGEST_PLAIN);
            let fields = self.form().await?;
            return Ok(Taken {
                fields,
                file_size: None,
            });
        }
        let boundary = multer::parse_boundary(&content_type).map_err(|_| refused(NO_BOUNDARY))?;
        let body = std::mem::take(self.body.get_mut().unwrap_or_else(PoisonError::into_inner));
        let body = BodyDataStream::new(Limited::new(body, self.limit));
        let (body, kept) = Paced::new(body);
        let (mut parts, mut texts) = (Multipart::new(body, boundary), HashMap::new());
        let (mut file_size, mut count) = (None, 0);
        while let Some(field) = parts.next_field().await.map_err(|error| broken(&error))? {
            kept.is_out();
            count += 1;
            if count > MOST_PARTS {
                return Err(refused(TOO_MANY_PARTS));
            }
            let part = Part { field, kept: &kept };
            place.take(part, (&mut texts, &mut file_size)).await?;
        }
        let filled_in = texts.into_iter().filter(|(_, text)| !text.is_empty());
        Ok(Taken {
            fields: Fields::of_texts("body", filled_in),
            file_size,
        })
    }
}

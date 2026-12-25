/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:44:02.214125
+ Revised: 	2026/12/25 18:44:02.214125
*/

//! A form with a large file in it, which goes to the disk as it comes in: the server has less
//! memory than one such file may take.

use std::collections::HashMap;
use std::sync::PoisonError;

use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use http_body_util::{BodyDataStream, LengthLimitError, Limited};
use multer::{Field, Multipart};
use tokio::fs::File;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::asked::TOO_LARGE;
use crate::form::NO_BOUNDARY;
use crate::{ApiError, Call, Fields};

/// The most a text field holds, and the most parts there may be: those of the Python server.
const LONGEST_TEXT: usize = 1024 * 1024;
const MOST_PARTS: usize = 1000;
const TEXT_TOO_LONG: &str = "Part exceeded maximum size of 1024KB.";
const TOO_MANY_PARTS: &str = "Too many fields. Maximum number of fields is 1000.";

/// What a form had beside the bytes of its file.
pub struct Taken {
    /// Its text fields.
    pub fields: Fields,
    /// How long the file is. None when there was none of that name.
    pub file_size: Option<u64>,
}

/// Where a form's file goes: the field's name, the file on the disk, and who is asked before each
/// piece of so many bytes is written.
pub struct Place<'a> {
    /// The name of the field.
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

async fn text(mut part: Field<'_>) -> Result<String, ApiError> {
    let mut text = Vec::new();
    while let Some(piece) = part.chunk().await.map_err(|error| broken(&error))? {
        if text.len() + piece.len() > LONGEST_TEXT {
            return Err(refused(TEXT_TOO_LONG));
        }
        text.extend_from_slice(&piece);
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

impl Place<'_> {
    /// Writes a file down, in the place of one of the same name before it.
    async fn write(&mut self, mut part: Field<'_>) -> Result<u64, ApiError> {
        let emptied = self.file.set_len(0).await;
        emptied.map_err(|error| unwritten(&error))?;
        let begun = self.file.rewind().await;
        begun.map_err(|error| unwritten(&error))?;
        let mut size = 0_u64;
        while let Some(piece) = part.chunk().await.map_err(|error| broken(&error))? {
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
            let fields = self.form().await?;
            return Ok(Taken {
                fields,
                file_size: None,
            });
        }
        let boundary = multer::parse_boundary(&content_type).map_err(|_| refused(NO_BOUNDARY))?;
        let body = std::mem::take(self.body.get_mut().unwrap_or_else(PoisonError::into_inner));
        let body = BodyDataStream::new(Limited::new(body, self.limit));
        let (mut parts, mut texts) = (Multipart::new(body, boundary), HashMap::new());
        let (mut file_size, mut count) = (None, 0);
        while let Some(part) = parts.next_field().await.map_err(|error| broken(&error))? {
            count += 1;
            if count > MOST_PARTS {
                return Err(refused(TOO_MANY_PARTS));
            }
            let name = part.name().unwrap_or_default().to_owned();
            match (part.file_name().is_some(), name == place.name) {
                (true, true) => file_size = Some(place.write(part).await?),
                (true, false) => {}
                (false, _) => drop(texts.insert(name, text(part).await?)),
            }
        }
        let filled_in = texts.into_iter().filter(|(_, text)| !text.is_empty());
        Ok(Taken {
            fields: Fields::of_texts("body", filled_in),
            file_size,
        })
    }
}

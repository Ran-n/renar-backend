/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:55.604288
+ Revised: 	2026/12/25 20:36:55.013146
*/

//! Answers that are files.

use std::io;

use axum::body::Body;
use axum::http::header::CONTENT_LENGTH;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use futures_util::stream;
use tokio::fs::File;
use tokio::io::AsyncReadExt;

use crate::plain;

/// How much of a file is in memory at a time.
const CHUNK: usize = 64 * 1024;

/// The next `length` bytes of a file, read as they are sent: a caller who reads slowly, or not at
/// all, holds one piece of it and not the whole.
pub fn file_body(file: File, length: u64) -> Body {
    let chunks = stream::try_unfold(file.take(length), |mut file| async move {
        let mut chunk = vec![0; CHUNK];
        let read = file.read(&mut chunk).await?;
        chunk.truncate(read);
        Ok::<_, io::Error>((read > 0).then_some((chunk, file)))
    });
    Body::from_stream(chunks)
}

/// The answer with a whole file, which was just opened.
///
/// # Errors
///
/// When the disk can't say how long it is.
pub async fn file_answer(file: File, kind: &'static str) -> io::Result<Response> {
    let length = file.metadata().await?.len();
    let mut response = plain(StatusCode::OK, kind, file_body(file, length));
    let headers = response.headers_mut();
    headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
    Ok(response)
}

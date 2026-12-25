/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.063151
+ Revised: 	2026/12/25 20:36:51.410875
*/

//! `GET /images/{hash}`: the stored pictures.

use std::io::{self, SeekFrom};
use std::path::Path;

use axum::http::header::{CACHE_CONTROL, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use renar_api_shared::{Answer, ApiError, Call, Route, Text, file_answer};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// A hash names one picture for good, so a copy never goes stale.
const FOR_GOOD: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");
const NOT_FOUND: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Not found");
const HASH_DIGITS: usize = 64;
/// As many first bytes as tell a picture's type.
const HEAD: u64 = 12;

/// The route of the pictures.
#[must_use]
pub fn images() -> Vec<Route> {
    vec![Route::new(Method::GET, "/images/{hash_}", image)]
}

/// The type of a picture by its first bytes: some are kept as the catalogue sent them, and the
/// name says nothing of it.
fn kind_of(picture: &[u8]) -> &'static str {
    if picture.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if picture.starts_with(b"RIFF") && picture.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if picture.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}

fn is_hash(text: &str) -> bool {
    let is_digit = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    text.len() == HASH_DIGITS && text.bytes().all(is_digit)
}

async fn stored(path: &Path) -> io::Result<Response> {
    let mut file = File::open(path).await?;
    let mut head = Vec::new();
    (&mut file).take(HEAD).read_to_end(&mut head).await?;
    file.seek(SeekFrom::Start(0)).await?;
    file_answer(file, kind_of(&head)).await
}

async fn image(call: Call) -> Answer {
    let mut path = call.path();
    let hash = path.required("hash_", &Text::any());
    path.finish()?;
    if !is_hash(&hash) {
        return Err(NOT_FOUND);
    }
    let file = call.app.pictures.path(&hash);
    let mut response = stored(&file).await.map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            NOT_FOUND
        } else {
            ApiError::Crash(format!("picture {hash} can't be read: {error}"))
        }
    })?;
    response.headers_mut().insert(CACHE_CONTROL, FOR_GOOD);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::{is_hash, kind_of};

    #[test]
    fn only_a_hash_reaches_the_disk() {
        assert!(is_hash(&"0a".repeat(32)));
        for other in ["../../.env", &"0A".repeat(32), &"0a".repeat(31), ""] {
            assert!(!is_hash(other), "{other}");
        }
    }

    #[test]
    fn a_picture_is_told_by_its_first_bytes() {
        assert_eq!(kind_of(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(kind_of(b"\xff\xd8\xff\xe0"), "image/jpeg");
        assert_eq!(kind_of(b"<svg"), "application/octet-stream");
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:17:52.195007
+ Revised: 	2026/12/28 13:19:16.398371
*/

//! Reading an upload: it goes to a file of its own while it is hashed.

use std::path::Path;

use axum::http::StatusCode;
use data_encoding::HEXLOWER;
use renar_api_shared::ApiError;
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

const CHUNK: usize = 1024 * 1024;
/// A file of an app is a ZIP.
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const NOT_AN_APP: ApiError = ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, "Not an APK");

/// What was read of an upload.
pub struct Digests {
    pub blake3: String,
    pub sha256: String,
    pub size: u64,
}

pub fn broken(doing: &str, error: &std::io::Error) -> ApiError {
    ApiError::Crash(format!("an app release can't be {doing}: {error}"))
}

/// Fills the buffer unless the source ends first.
async fn filled(
    source: &mut (impl AsyncRead + Unpin),
    buffer: &mut [u8],
) -> Result<usize, ApiError> {
    let mut length = 0;
    while length < buffer.len() {
        let read = source.read(&mut buffer[length..]).await;
        let read = read.map_err(|error| broken("read", &error))?;
        if read == 0 {
            break;
        }
        length += read;
    }
    Ok(length)
}

fn too_large(most: u64) -> ApiError {
    let reason = format!("APK larger than {} MiB", most / (1024 * 1024));
    ApiError::Explained(StatusCode::PAYLOAD_TOO_LARGE, reason)
}

/// Copies an upload into a file while hashing it, refusing one that is no ZIP or over `most`.
pub async fn copy(
    source: &mut (impl AsyncRead + Unpin),
    part: &Path,
    most: u64,
) -> Result<Digests, ApiError> {
    let mut out = fs::File::create(part)
        .await
        .map_err(|error| broken("made", &error))?;
    let (mut blake3, mut sha256, mut size) = (blake3::Hasher::new(), Sha256::new(), 0_u64);
    let mut buffer = vec![0; CHUNK];
    loop {
        let length = filled(source, &mut buffer).await?;
        let chunk = &buffer[..length];
        if size == 0 && !chunk.starts_with(ZIP_MAGIC) {
            return Err(NOT_AN_APP);
        }
        if length == 0 {
            break;
        }
        size = size.saturating_add(u64::try_from(length).unwrap_or(u64::MAX));
        if size > most {
            return Err(too_large(most));
        }
        blake3.update(chunk);
        sha256.update(chunk);
        let written = out.write_all(chunk).await;
        written.map_err(|error| broken("written", &error))?;
    }
    out.flush()
        .await
        .map_err(|error| broken("written", &error))?;
    // Its row must not outlive it: a power cut would leave a release with an empty file.
    out.sync_all()
        .await
        .map_err(|error| broken("written", &error))?;
    let sha256 = HEXLOWER.encode(&sha256.finalize());
    Ok(Digests {
        blake3: blake3.finalize().to_hex().to_string(),
        sha256,
        size,
    })
}

#[cfg(test)]
mod tests {
    use renar_api_shared::ApiError;

    use super::{copy, filled};

    fn refusal<T>(copied: Result<T, ApiError>) -> String {
        match copied {
            Err(ApiError::Refused(status, reason)) => format!("{} {reason}", status.as_u16()),
            Err(ApiError::Explained(status, reason)) => format!("{} {reason}", status.as_u16()),
            _ => "taken".to_owned(),
        }
    }

    #[tokio::test]
    async fn only_a_zip_within_the_limit_is_taken() {
        let part = std::env::temp_dir().join(format!("renar-part-{}", std::process::id()));
        for (bytes, answer) in [
            (&b""[..], "422 Not an APK"),
            (b"PK\x03", "422 Not an APK"),
            (b"MZ\x03\x04rest", "422 Not an APK"),
            (b"PK\x03\x04rest", "taken"),
            (b"PK\x03\x04longer than ten", "413 APK larger than 0 MiB"),
        ] {
            let mut source = bytes;
            let copied = copy(&mut source, &part, 10).await;
            assert_eq!(refusal(copied), answer, "{bytes:?}");
        }
        let mut two = tokio::io::AsyncReadExt::chain(&b"PK"[..], &b"\x03\x04"[..]);
        let mut buffer = [0; 8];
        assert_eq!(filled(&mut two, &mut buffer).await.expect("read"), 4);
        std::fs::remove_file(part).expect("it goes");
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.260116
+ Revised: 	2026/12/25 14:35:52.260116
*/

//! Codes of an authenticator app (TOTP) and the sealed secret they are made from.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use chrono::{DateTime, Utc};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use sha1::Sha1;

use crate::same_secret;

const STEP_S: i64 = 30;
const DIGITS: usize = 6;
const NONCE_BYTES: usize = 12;

/// An account's sealed authenticator secret: AES-256-GCM, the nonce first, the account's id as associated data, so a
/// secret copied to another account doesn't open.
#[derive(Debug, Clone, Copy)]
pub struct Sealed<'a> {
    /// The account it was sealed for.
    pub user_id: i32,
    /// Nonce, ciphertext and tag.
    pub bytes: &'a [u8],
}

/// Opens a sealed secret; `None` when it was sealed for another account or with another key, or was changed.
#[must_use]
pub fn open_sealed(key: &[u8], sealed: Sealed<'_>) -> Option<String> {
    let (nonce, msg) = sealed.bytes.split_at_checked(NONCE_BYTES)?;
    let aad = format!("renar-admin-totp:{}", sealed.user_id);
    let cipher = <Aes256Gcm as KeyInit>::new_from_slice(key).ok()?;
    let opened = cipher
        .decrypt(
            &Nonce::try_from(nonce).ok()?,
            Payload {
                msg,
                aad: aad.as_bytes(),
            },
        )
        .ok()?;
    String::from_utf8(opened).ok()
}

/// The six digits of one time step (RFC 6238 over SHA-1).
fn code_at(secret: &[u8], step: i64) -> Option<String> {
    let mut mac = <Hmac<Sha1> as hmac::KeyInit>::new_from_slice(secret).ok()?;
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let start = usize::from(digest.last()? & 0x0f);
    let word: [u8; 4] = digest.get(start..start + 4)?.try_into().ok()?;
    let number = (u32::from_be_bytes(word) & 0x7fff_ffff) % 1_000_000;
    Some(format!("{number:0DIGITS$}"))
}

/// The bytes of a secret as authenticator apps write it.
fn secret_bytes(secret: &str) -> Option<Vec<u8>> {
    BASE32_NOPAD
        .decode(secret.trim_end_matches('=').to_uppercase().as_bytes())
        .ok()
}

/// The code an authenticator app shows for the secret; `None` when it isn't a secret.
#[must_use]
pub fn current_code(secret: &str, now: DateTime<Utc>) -> Option<String> {
    code_at(&secret_bytes(secret)?, now.timestamp().div_euclid(STEP_S))
}

/// The time step whose code was typed: the present one, the one before or the one after. Spaces don't count.
#[must_use]
pub fn matching_step(secret: &str, code: &str, now: DateTime<Utc>) -> Option<i64> {
    let code = code.replace(' ', "");
    if code.len() != DIGITS || !code.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let secret = secret_bytes(secret)?;
    let present = now.timestamp().div_euclid(STEP_S);
    let shown =
        |step: &i64| code_at(&secret, *step).is_some_and(|right| same_secret(&right, &code));
    [present, present - 1, present + 1].into_iter().find(shown)
}

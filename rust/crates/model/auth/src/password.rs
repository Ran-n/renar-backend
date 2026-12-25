/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.547161
+ Revised: 	2026/12/25 14:35:52.547161
*/

//! Password hashes (bcrypt).

use std::sync::LazyLock;

/// The longest password bcrypt reads, in bytes. A longer one fits no hash: it is never cut short.
pub const BCRYPT_MAX_BYTES: usize = 72;
const COST: u32 = 12;

/// A password that can't be hashed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the password can't be hashed")]
pub struct HashError;

/// A hash no password opens, checked when there is no account, so the answer takes as long as for a real one.
static DECOY: LazyLock<Option<String>> =
    LazyLock::new(|| hash_password("no account has this password").ok());

/// Hashes a password. Slow on purpose: call it off the async threads.
///
/// # Errors
///
/// [`HashError`] for a password longer than [`BCRYPT_MAX_BYTES`].
pub fn hash_password(password: &str) -> Result<String, HashError> {
    if password.len() > BCRYPT_MAX_BYTES {
        return Err(HashError);
    }
    bcrypt::hash(password, COST).map_err(|_| HashError)
}

/// Whether the password made this hash. Something that isn't a hash fits nothing. As slow as [`hash_password`].
#[must_use]
pub fn password_fits(password: &str, hash: &str) -> bool {
    if password.len() > BCRYPT_MAX_BYTES {
        return false;
    }
    bcrypt::verify(password, hash).unwrap_or_else(|error| {
        tracing::debug!(%error, "password check refused");
        false
    })
}

/// Spends the time of a password check when there is nothing to check.
pub fn check_decoy(password: &str) {
    let fits = DECOY
        .as_deref()
        .is_some_and(|hash| password_fits(password, hash));
    tracing::trace!(fits, "checked the decoy");
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.547161
+ Revised: 	2026/12/25 15:41:01.473706
*/

//! Password hashes (bcrypt).

use std::sync::OnceLock;

/// The longest password bcrypt reads, in bytes. A longer one fits no hash: it is never cut short.
pub const BCRYPT_MAX_BYTES: usize = 72;

/// A password that can't be hashed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the password can't be hashed")]
pub struct HashError;

/// How much work a new hash takes, and so guessing at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HashCost(u32);

impl HashCost {
    /// The server's.
    pub const REAL: Self = Self(12);
    /// The least bcrypt does, for made-up accounts that nobody guesses at. Nothing the server
    /// reads can choose it: only a program that puts a server together in its own code.
    pub const LEAST: Self = Self(4);
}

/// Makes password hashes of one cost. Slow on purpose: call it off the async threads.
#[derive(Debug)]
pub struct Hasher {
    cost: HashCost,
    /// A hash no password opens, checked when there is no account, so the answer takes as long
    /// as for a real one.
    decoy: OnceLock<Option<String>>,
}

impl Hasher {
    /// One that makes hashes of this cost.
    #[must_use]
    pub const fn new(cost: HashCost) -> Self {
        Self {
            cost,
            decoy: OnceLock::new(),
        }
    }

    /// Hashes a password, or an e-mailed code.
    ///
    /// # Errors
    ///
    /// [`HashError`] for one longer than [`BCRYPT_MAX_BYTES`].
    pub fn hash(&self, password: &str) -> Result<String, HashError> {
        if password.len() > BCRYPT_MAX_BYTES {
            return Err(HashError);
        }
        bcrypt::hash(password, self.cost.0).map_err(|_| HashError)
    }

    /// Spends the time of a password check when there is nothing to check.
    pub fn check_decoy(&self, password: &str) {
        let decoy = self
            .decoy
            .get_or_init(|| self.hash("no account has this password").ok());
        let fits = decoy
            .as_deref()
            .is_some_and(|hash| password_fits(password, hash));
        tracing::trace!(fits, "checked the decoy");
    }
}

/// Whether the password made this hash. Something that isn't a hash fits nothing. As slow as
/// [`Hasher::hash`].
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

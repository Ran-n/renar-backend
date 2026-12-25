/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.614162
+ Revised: 	2026/12/25 14:35:52.614162
*/

//! Recovery codes: `xxxx-xxxx-xxxx`, each good once, kept as BLAKE3 hashes.

const CHARS: usize = 12;

/// What was typed, without spaces or dashes, in lower case.
fn plain(code: &str) -> String {
    code.replace(['-', ' '], "").to_lowercase()
}

/// Whether this is a recovery code rather than an authenticator's six digits.
#[must_use]
pub fn looks_like_recovery_code(code: &str) -> bool {
    let code = plain(code);
    code.len() == CHARS && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The form a recovery code is stored in. A fast hash is enough: the codes are random, 60 bits each.
#[must_use]
pub fn recovery_code_hash(code: &str) -> String {
    blake3::hash(plain(code).as_bytes()).to_hex().to_string()
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.614162
+ Revised: 	2026/12/25 15:41:01.551634
*/

//! Recovery codes: `xxxx-xxxx-xxxx`, each good once, kept as BLAKE3 hashes.

use rand::seq::IndexedRandom;

const CHARS: usize = 12;
const GROUP: usize = 4;
/// How many codes an account gets at once.
const PER_ACCOUNT: usize = 10;
/// 32 letters and digits, without those that read alike, so each carries five bits.
const ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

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

fn new_code() -> String {
    let mut rng = rand::rng();
    let mut code = String::with_capacity(CHARS + CHARS / GROUP);
    for place in 0..CHARS {
        if place > 0 && place % GROUP == 0 {
            code.push('-');
        }
        code.extend(ALPHABET.choose(&mut rng).copied().map(char::from));
    }
    code
}

/// The codes of one account. They are shown once and never stored as they are.
#[must_use]
pub fn new_recovery_codes() -> Vec<String> {
    std::iter::repeat_with(new_code).take(PER_ACCOUNT).collect()
}

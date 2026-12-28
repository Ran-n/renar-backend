/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.401508
+ Revised: 	2026/12/28 04:43:53.635437
*/

//! The rules of signing in: names, passwords, tokens, the challenge of a second step and its codes.
//!
//! Everything here answers exactly like the Python server's `users` package, so a token, hash or sealed secret made by
//! either is good for both. No database and no HTTP: who an account is and what a refusal looks like belong to the
//! crates that call this one.

mod access;
mod authenticator;
mod challenge;
mod email;
mod name;
mod panel;
mod password;
mod recovery;
mod token;
mod unicode;

pub use access::{Access, access_token, read_access, session_hash};
pub use authenticator::{
    Sealed, current_code, matching_step, new_secret, open_sealed, seal, secret_link,
};
pub use challenge::{
    Challenge, Claimed, Spent, Stage, fingerprint, issue_challenge, read_challenge,
};
pub use email::{AddressProblem, read_address};
pub use name::{
    NameProblem, casefold, email_hash, email_key, normalize_email, typed_email, username_key,
};
pub use panel::{
    PANEL_SESSION_S, PanelSession, PanelStage, issue_panel_session, panel_fingerprint,
    read_panel_session,
};
pub use password::{BCRYPT_MAX_BYTES, HashCost, HashError, Hasher, password_fits};
pub use recovery::{looks_like_recovery_code, new_recovery_codes, recovery_code_hash};
pub use token::TokenError;
pub use unicode::{is_space, lower, strip};

use subtle::ConstantTimeEq;

/// Compares what a caller sent with a secret, in the same time whatever they share.
#[must_use]
pub fn same_secret(given: &str, expected: &str) -> bool {
    given.as_bytes().ct_eq(expected.as_bytes()).into()
}

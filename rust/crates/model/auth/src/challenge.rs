/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.338740
+ Revised: 	2026/12/25 18:17:07.252779
*/

//! The challenge a right password gets when a step is still missing: a token for that step only, good for ten minutes.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use data_encoding::HEXLOWER;
use serde::Serialize;
use serde_json::Value;

use crate::token::{Claims, Reading, TokenError, read, sign, unverified_claims};

const AUDIENCE: &str = "renar-login-challenge";
const LIFETIME_S: i64 = 10 * 60;
const FINGERPRINT_CHARS: usize = 16;

/// The step a challenge opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Typing a code of the account's authenticator.
    Code,
    /// Setting up an authenticator, which an account with a role must have.
    Enrol,
}

impl Stage {
    const fn name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Enrol => "enrol",
        }
    }
}

#[derive(Serialize)]
struct Issued<'a> {
    sub: String,
    stage: &'static str,
    fp: &'a str,
    aud: &'static str,
    iat: i64,
    exp: i64,
    jti: String,
}

/// A challenge to make: for whom, for which step, and the fingerprint of the account as it is now.
#[derive(Debug, Clone, Copy)]
pub struct Challenge<'a> {
    /// The account's id.
    pub user_id: i32,
    /// The step it opens.
    pub stage: Stage,
    /// See [`fingerprint`].
    pub fingerprint: &'a str,
}

/// What a valid challenge claims; the account's fingerprint is still to be compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimed {
    /// The account's id.
    pub user_id: i32,
    /// The account's fingerprint when it was made.
    pub fingerprint: String,
    id: String,
    ends: i64,
}

/// A short digest of an account's password hash, authenticator version and the server's key: when any of them changes,
/// every challenge made before stops working.
#[must_use]
pub fn fingerprint(password_hash: &str, authenticator_version: i32, key: &str) -> String {
    digest(&[password_hash, &authenticator_version.to_string(), key])
}

/// A short digest of several texts.
pub(crate) fn digest(parts: &[&str]) -> String {
    let mut digest = blake3::hash(parts.join("\0").as_bytes())
        .to_hex()
        .to_string();
    digest.truncate(FINGERPRINT_CHARS);
    digest
}

/// Makes a challenge.
#[must_use]
pub fn issue_challenge(challenge: Challenge<'_>, key: &str, now: DateTime<Utc>) -> String {
    let iat = now.timestamp();
    let claims = Issued {
        sub: challenge.user_id.to_string(),
        stage: challenge.stage.name(),
        fp: challenge.fingerprint,
        aud: AUDIENCE,
        iat,
        exp: iat + LIFETIME_S,
        jti: HEXLOWER.encode(&rand::random::<[u8; 16]>()),
    };
    sign(&claims, key)
}

/// Reads a challenge for `stage`.
///
/// # Errors
///
/// Why it isn't good; whoever sent it is told only to sign in again.
pub fn read_challenge(
    token: &str,
    stage: Stage,
    (key, now): (&str, DateTime<Utc>),
) -> Result<Claimed, TokenError> {
    let claims = read(
        token,
        Reading {
            key,
            now,
            audience: Some(AUDIENCE),
        },
    )?;
    let text = |name: &str| claims.get(name).and_then(Value::as_str);
    if text("stage") != Some(stage.name()) {
        return Err(TokenError::Claim);
    }
    Ok(Claimed {
        user_id: text("sub")
            .and_then(|sub| sub.parse().ok())
            .ok_or(TokenError::Claim)?,
        fingerprint: text("fp").unwrap_or_default().to_owned(),
        id: text("jti").ok_or(TokenError::Claim)?.to_owned(),
        ends: claims
            .get("exp")
            .and_then(Value::as_i64)
            .ok_or(TokenError::Claim)?,
    })
}

impl Claimed {
    /// Whether a token claims to be a challenge at all, whoever signed it: the set-up takes either kind.
    #[must_use]
    pub fn is_claimed_by(token: &str) -> bool {
        let audience = |claims: Claims| claims.get("aud").and_then(Value::as_str) == Some(AUDIENCE);
        unverified_claims(token).is_some_and(audience)
    }
}

/// The challenges that already signed someone in, so none does it twice. Kept until each would have ended anyway.
#[derive(Default)]
pub struct Spent(Mutex<HashMap<String, i64>>);

impl Spent {
    /// Whether the challenge was used.
    pub fn contains(&self, challenge: &Claimed) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&challenge.id)
    }

    /// Uses the challenge up. False when another request was first.
    pub fn spend(&self, challenge: &Claimed, now: DateTime<Utc>) -> bool {
        let mut spent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        spent.retain(|_, ends| *ends > now.timestamp());
        spent.insert(challenge.id.clone(), challenge.ends).is_none()
    }
}

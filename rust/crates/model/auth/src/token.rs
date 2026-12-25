/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.688298
+ Revised: 	2026/12/25 14:35:52.688298
*/

//! Signed tokens (JWT, HS256), read with the rules of `PyJWT`: no leeway, and an audience nobody asked for refuses.

use chrono::{DateTime, Utc};
use data_encoding::BASE64URL_NOPAD;
use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::Sha256;

/// The header of every token made here, as `PyJWT` writes it.
const HEADER: &str = r#"{"alg":"HS256","typ":"JWT"}"#;

/// Why a token isn't accepted. The words are for the log: a caller answers them all alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// It isn't a token at all.
    #[error("malformed")]
    Malformed,
    /// It names another way of signing.
    #[error("another algorithm")]
    Algorithm,
    /// Another key signed it, or it was changed.
    #[error("bad signature")]
    Signature,
    /// Its time is over.
    #[error("expired")]
    Expired,
    /// Its time hasn't come.
    #[error("not valid yet")]
    TooEarly,
    /// It was made for something else.
    #[error("another audience")]
    Audience,
    /// A claim is missing or of the wrong kind.
    #[error("a claim is missing or unusable")]
    Claim,
}

pub(crate) type Claims = Map<String, Value>;

/// How a token is read: the key, the moment, and whom it must be for (`None`: for nobody in particular).
#[derive(Clone, Copy)]
pub(crate) struct Reading<'a> {
    pub(crate) key: &'a str,
    pub(crate) now: DateTime<Utc>,
    pub(crate) audience: Option<&'a str>,
}

/// Seconds since 1970, with microseconds. Going through text rounds like Python's own division.
pub(crate) fn seconds(moment: DateTime<Utc>) -> f64 {
    format!(
        "{}.{:06}",
        moment.timestamp(),
        moment.timestamp_subsec_micros()
    )
    .parse()
    .unwrap_or_default()
}

fn mac(key: &str, signed: &str) -> Hmac<Sha256> {
    // An HMAC key may have any length, so this never refuses one.
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())
        .unwrap_or_else(|_| unreachable!("any key length is fine"));
    mac.update(signed.as_bytes());
    mac
}

/// A token with `claims`, in the order they are declared.
pub(crate) fn sign(claims: &impl Serialize, key: &str) -> String {
    // Claims are plain texts and numbers, which always have a JSON form.
    let claims =
        serde_json::to_vec(claims).unwrap_or_else(|_| unreachable!("claims are plain values"));
    let signed = format!(
        "{}.{}",
        BASE64URL_NOPAD.encode(HEADER.as_bytes()),
        BASE64URL_NOPAD.encode(&claims)
    );
    let signature = BASE64URL_NOPAD.encode(&mac(key, &signed).finalize().into_bytes());
    format!("{signed}.{signature}")
}

fn decoded(part: &str) -> Result<Vec<u8>, TokenError> {
    BASE64URL_NOPAD
        .decode(part.trim_end_matches('=').as_bytes())
        .map_err(|_| TokenError::Malformed)
}

/// The claims of a token as they stand, whoever signed it.
pub(crate) fn unverified_claims(token: &str) -> Option<Claims> {
    let claims = decoded(token.split('.').nth(1)?).ok()?;
    serde_json::from_slice(&claims).ok()
}

/// The claims of a token this server's key signed, whose times and audience fit.
pub(crate) fn read(token: &str, reading: Reading<'_>) -> Result<Claims, TokenError> {
    let (signed, signature) = token.rsplit_once('.').ok_or(TokenError::Malformed)?;
    let (header, claims) = signed.split_once('.').ok_or(TokenError::Malformed)?;
    let header: Claims =
        serde_json::from_slice(&decoded(header)?).map_err(|_| TokenError::Malformed)?;
    let (claims, signature) = (decoded(claims)?, decoded(signature)?);
    if header.get("alg").and_then(Value::as_str) != Some("HS256") {
        return Err(TokenError::Algorithm);
    }
    mac(reading.key, signed)
        .verify_slice(&signature)
        .map_err(|_| TokenError::Signature)?;
    let claims = serde_json::from_slice(&claims).map_err(|_| TokenError::Malformed)?;
    check_times(&claims, seconds(reading.now))?;
    check_audience(&claims, reading.audience)?;
    check_texts(&claims)?;
    Ok(claims)
}

/// A claim that is a moment, in whole seconds; `None` when it isn't there.
fn moment(claims: &Claims, name: &str) -> Result<Option<f64>, TokenError> {
    let number = |value: &Value| value.as_f64().map(f64::trunc).ok_or(TokenError::Claim);
    claims.get(name).map(number).transpose()
}

fn check_times(claims: &Claims, now: f64) -> Result<(), TokenError> {
    for start in ["iat", "nbf"] {
        if moment(claims, start)?.is_some_and(|start| start > now) {
            return Err(TokenError::TooEarly);
        }
    }
    if moment(claims, "exp")?.is_some_and(|end| end <= now) {
        return Err(TokenError::Expired);
    }
    Ok(())
}

fn check_audience(claims: &Claims, wanted: Option<&str>) -> Result<(), TokenError> {
    let named = match claims.get("aud") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(one)) if one.is_empty() => Vec::new(),
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        Some(_) => return Err(TokenError::Audience),
    };
    let fits = wanted.map_or(named.is_empty(), |wanted| named.contains(&wanted));
    if fits {
        Ok(())
    } else {
        Err(TokenError::Audience)
    }
}

/// Whom a token names, and its own id, are texts when they are there.
fn check_texts(claims: &Claims) -> Result<(), TokenError> {
    let texts = ["sub", "jti"]
        .iter()
        .filter_map(|name| claims.get(*name))
        .all(Value::is_string);
    if texts {
        Ok(())
    } else {
        Err(TokenError::Claim)
    }
}

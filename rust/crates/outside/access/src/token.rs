/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.689584
+ Revised: 	2026/12/25 17:49:05.689584
*/

//! Access's token (JWT, RS256), checked in the order and with the reasons of the Python server's library.

use chrono::{DateTime, Utc};
use data_encoding::BASE64URL_NOPAD;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde_json::{Map, Value};

/// How far apart the two clocks may be, in seconds.
const CLOCK_SKEW_S: f64 = 60.0;
const INVALID: &str = "invalid token";

type Claims = Map<String, Value>;
/// The two numbers of an RSA key, big-endian.
pub(crate) type Key = RsaPublicKeyComponents<Vec<u8>>;

/// A token taken apart; nothing in it is to be believed yet.
pub(crate) struct Token<'a> {
    header: Claims,
    claims: Vec<u8>,
    signed: &'a [u8],
    signature: Vec<u8>,
}

fn part(text: &str) -> Option<Vec<u8>> {
    BASE64URL_NOPAD
        .decode(text.trim_end_matches('=').as_bytes())
        .ok()
}

impl<'a> Token<'a> {
    /// Takes a token apart, if it is one.
    pub(crate) fn read(token: &'a str) -> Option<Self> {
        let (signed, signature) = token.rsplit_once('.')?;
        let (header, claims) = signed.split_once('.')?;
        let header: Claims = serde_json::from_slice(&part(header)?).ok()?;
        // Neither is something Access writes, and this server knows no critical extension.
        let is_plain = header.get("kid").is_none_or(Value::is_string)
            && !header.contains_key("crit")
            && header.get("b64") != Some(&Value::Bool(false));
        let token = Self {
            header,
            claims: part(claims)?,
            signed: signed.as_bytes(),
            signature: part(signature)?,
        };
        // Python reads the claims here too, though it checks them later.
        let is_object = serde_json::from_slice::<Claims>(&token.claims).is_ok();
        (is_plain && is_object).then_some(token)
    }

    /// The name of the key it says it was signed with.
    pub(crate) fn key_id(&self) -> Option<&str> {
        self.header.get("kid").and_then(Value::as_str)
    }

    /// Checks who signed it, for whom and until when.
    pub(crate) fn check(
        &self,
        key: &Key,
        (issuer, audience): (&str, &str),
        now: DateTime<Utc>,
    ) -> Result<(), &'static str> {
        if self.header.get("alg").and_then(Value::as_str) != Some("RS256") {
            return Err(INVALID);
        }
        key.verify(&RSA_PKCS1_2048_8192_SHA256, self.signed, &self.signature)
            .map_err(|_| "bad signature")?;
        let claims: Claims = serde_json::from_slice(&self.claims).map_err(|_| INVALID)?;
        let is_missing = |name: &&str| claims.get(*name).is_none_or(Value::is_null);
        if ["exp", "aud", "iss"].iter().any(is_missing) {
            return Err("missing claim");
        }
        check_times(&claims, now)?;
        if claims.get("iss").and_then(Value::as_str) != Some(issuer) {
            return Err("wrong iss");
        }
        check_audience(claims.get("aud"), audience)?;
        let is_text = |name: &&str| claims.get(*name).is_none_or(Value::is_string);
        if ["sub", "jti"].iter().all(is_text) {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
}

fn check_times(claims: &Claims, now: DateTime<Utc>) -> Result<(), &'static str> {
    let now = (now - DateTime::UNIX_EPOCH).as_seconds_f64();
    let moment = |name| match claims.get(name) {
        None => Ok(None),
        Some(value) => value.as_f64().map(Some).ok_or(INVALID),
    };
    for start in ["iat", "nbf"] {
        if moment(start)?.is_some_and(|start| start.trunc() > now + CLOCK_SKEW_S) {
            return Err(INVALID);
        }
    }
    if moment("exp")?.is_none_or(|end| end.trunc() <= now - CLOCK_SKEW_S) {
        return Err("expired");
    }
    Ok(())
}

fn check_audience(named: Option<&Value>, wanted: &str) -> Result<(), &'static str> {
    let named = match named {
        Some(Value::String(one)) if one.is_empty() => return Err("missing claim"),
        Some(Value::Array(many)) if many.is_empty() => return Err("missing claim"),
        Some(Value::String(one)) => vec![Some(one.as_str())],
        Some(Value::Array(many)) => many.iter().map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let is_for_us = named.iter().all(Option::is_some) && named.contains(&Some(wanted));
    if is_for_us { Ok(()) } else { Err("wrong aud") }
}

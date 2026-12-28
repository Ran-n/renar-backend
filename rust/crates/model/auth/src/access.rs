/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:52.180315
+ Revised: 	2026/12/28 04:43:53.529662
*/

//! The app's access token: who is signed in, and since when.

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::Value;

use crate::token::{Reading, TokenError, read, seconds, sign};

const MICROSECONDS: f64 = 1e6;

#[derive(Serialize)]
struct Claims {
    sub: String,
    exp: i64,
    iat: i64,
    iat_ts: f64,
}

/// What a valid access token says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Access {
    /// The account's id.
    pub user_id: i32,
    /// When it was made, in seconds since 1970; missing in tokens of long ago.
    pub issued_at: Option<f64>,
}

impl Access {
    /// Whether the token was made before `moment`, or doesn't say when: a password change ends such a
    /// token, and so does turning an authenticator on.
    #[must_use]
    pub fn is_older_than(&self, moment: DateTime<Utc>) -> bool {
        self.issued_at
            .and_then(exact_moment)
            .is_none_or(|made| made < moment)
    }
}

/// The moment to the microsecond, rounded half to even like Python's `fromtimestamp`.
fn exact_moment(seconds: f64) -> Option<DateTime<Utc>> {
    let micros = format!("{:.0}", (seconds.fract() * MICROSECONDS).round_ties_even())
        .parse()
        .ok()?;
    let whole = format!("{:.0}", seconds.trunc()).parse().ok()?;
    DateTime::from_timestamp(whole, 0)?.checked_add_signed(TimeDelta::microseconds(micros))
}

/// A new access token for an account, good for `minutes` from `now`.
#[must_use]
pub fn access_token(user_id: i32, key: &str, (now, minutes): (DateTime<Utc>, i64)) -> String {
    let iat = now.timestamp();
    let claims = Claims {
        sub: user_id.to_string(),
        exp: iat + minutes * 60,
        iat,
        iat_ts: seconds(now),
    };
    sign(&claims, key)
}

/// What the server keeps of a session's token, to know it again without being able to use it.
#[must_use]
pub fn session_hash(token: &str) -> [u8; 32] {
    blake3::hash(token.as_bytes()).into()
}

/// Reads an access token. One made for the panel or for a sign-in's second step is refused: it names an audience.
///
/// # Errors
///
/// Why the token isn't good; whoever sent it is told only that it isn't.
pub fn read_access(token: &str, key: &str, now: DateTime<Utc>) -> Result<Access, TokenError> {
    let claims = read(
        token,
        Reading {
            key,
            now,
            audience: None,
        },
    )?;
    let user_id = claims
        .get("sub")
        .and_then(Value::as_str)
        .and_then(|sub| sub.parse().ok());
    let issued_at = claims.get("iat_ts").and_then(Value::as_f64);
    Ok(Access {
        user_id: user_id.ok_or(TokenError::Claim)?,
        issued_at,
    })
}

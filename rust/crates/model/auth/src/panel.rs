/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.498817
+ Revised: 	2026/12/25 17:49:05.498817
*/

//! The panel's session: a signed cookie that says who signed in, how far they got and, for a paired phone, which one.
//!
//! Nothing is stored. The cookie carries a digest of the account's role, authenticator and password, and is only good
//! while they are the same, so a revoked role or a new password ends every session at once.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

use crate::challenge::digest;
use crate::token::{Reading, TokenError, read, sign};

/// It keeps an app's token from ever passing for a panel session, and the reverse.
const AUDIENCE: &str = "renar-admin";
const ACCOUNT: &str = "acct:";
/// The one way a session is left without its end, however far it got: the browser forgets it after this long.
pub const PANEL_SESSION_S: i64 = 8 * 60 * 60;
/// How long the code may take after the password.
const CODE_STEP_S: i64 = 10 * 60;

/// How far a sign-in to the panel got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelStage {
    /// The whole way.
    Full,
    /// The password passed, the code is missing.
    Code,
    /// The password passed, and there is no authenticator yet: it must be set up.
    Enrol,
}

impl PanelStage {
    const fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Code => "code",
            Self::Enrol => "enrol",
        }
    }

    fn named(name: &str) -> Option<Self> {
        let stages = [Self::Full, Self::Code, Self::Enrol];
        stages.into_iter().find(|stage| stage.name() == name)
    }
}

/// A panel session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelSession {
    /// The account's id.
    pub user_id: i32,
    /// How far the sign-in got.
    pub stage: PanelStage,
    /// The paired phone that signed in, if one did.
    pub device_id: Option<i32>,
    /// See [`panel_fingerprint`].
    pub fingerprint: String,
}

#[derive(Serialize)]
struct Claims<'a> {
    sub: String,
    cred: &'a str,
    stage: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    dev: Option<i32>,
    aud: &'static str,
    iat: i64,
    exp: i64,
}

/// A short digest of what a session depends on: the account's role, its authenticator's version, its password hash and
/// the server's key.
#[must_use]
pub fn panel_fingerprint(role: &str, (version, password_hash): (i32, &str), key: &str) -> String {
    digest(&[role, &version.to_string(), password_hash, key])
}

/// Signs a session that begins now.
#[must_use]
pub fn issue_panel_session(session: &PanelSession, key: &str, now: DateTime<Utc>) -> String {
    let iat = now.timestamp();
    let lifetime = match session.stage {
        PanelStage::Code => CODE_STEP_S,
        PanelStage::Full | PanelStage::Enrol => PANEL_SESSION_S,
    };
    let claims = Claims {
        sub: format!("{ACCOUNT}{}", session.user_id),
        cred: &session.fingerprint,
        stage: session.stage.name(),
        dev: session.device_id,
        aud: AUDIENCE,
        iat,
        exp: iat + lifetime,
    };
    sign(&claims, key)
}

/// Reads a session this server signed. Its fingerprint and its phone are still to be compared with the account's.
///
/// # Errors
///
/// Why it isn't good.
pub fn read_panel_session(
    token: &str,
    key: &str,
    now: DateTime<Utc>,
) -> Result<PanelSession, TokenError> {
    let audience = Some(AUDIENCE);
    let claims = read(token, Reading { key, now, audience })?;
    let text = |name: &str| claims.get(name).and_then(Value::as_str);
    let user_id = text("sub")
        .and_then(|sub| sub.strip_prefix(ACCOUNT))
        .and_then(|id| id.parse().ok());
    let stage = claims.get("stage").map_or(Some(PanelStage::Full), |stage| {
        PanelStage::named(stage.as_str()?)
    });
    let device_id = match claims.get("dev") {
        None | Some(Value::Null) => None,
        // One that is no number is nobody's phone, never "no phone".
        Some(id) => Some(whole(id).ok_or(TokenError::Claim)?),
    };
    Ok(PanelSession {
        user_id: user_id.ok_or(TokenError::Claim)?,
        stage: stage.ok_or(TokenError::Claim)?,
        device_id,
        fingerprint: text("cred").unwrap_or_default().to_owned(),
    })
}

fn whole(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|value| i32::try_from(value).ok())
}

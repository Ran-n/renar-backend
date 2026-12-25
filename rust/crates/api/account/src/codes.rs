/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.123122
+ Revised: 	2026/12/25 19:20:53.856750
*/

//! Codes of an account's authenticator, wherever they are asked for.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, App};
use renar_model_auth::{
    Sealed, looks_like_recovery_code, matching_step, open_sealed, recovery_code_hash,
};
use renar_model_guard::{Guess, Subject};
use renar_platform_database::Work;
use renar_platform_settings::SealingKeyError;

use crate::credentials::{TOO_MANY, slow_down};

/// The longest text that is looked at: "123 456" or a recovery code, with room for stray spaces.
pub const LONGEST_CODE: usize = 32;
/// What a wrong code is answered with.
pub const WRONG: &str = "Wrong authenticator code";

/// Which codes are good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    /// Those of the authenticator.
    AppOnly,
    /// Recovery codes too: for signing in, when the phone is lost.
    WithRecovery,
}

/// A code someone typed.
#[derive(Debug, Clone, Copy)]
pub struct Attempt<'a> {
    /// The code.
    pub code: &'a str,
    /// The caller's address.
    pub ip: &'a str,
    /// What a wrong one is answered with. Not 401 on a route of a session: the app takes that for
    /// the session's end.
    pub refused: StatusCode,
    /// Which codes are good.
    pub kinds: Kinds,
}

/// What a code turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// Right. A recovery code is used up: so many are left.
    Accepted {
        /// None when it was the authenticator's.
        recovery_left: Option<i64>,
    },
    /// Not one of the account's.
    Wrong,
    /// Right, but used before.
    Reused,
}

/// Accepts a code once.
///
/// # Errors
///
/// When it is wrong or used, or the account's budget for codes is spent.
pub async fn check_code(app: &App, id: i32, attempt: Attempt<'_>) -> Result<(), ApiError> {
    let subject = Subject::AuthenticatorCode(id);
    let guess = reserve_guess(app, &subject, attempt.ip)?;
    let checked = try_code(app, id, (attempt.code, attempt.kinds)).await?;
    if matches!(checked, Checked::Accepted { .. }) {
        app.budgets.clear(&subject, attempt.ip);
        return Ok(());
    }
    let ip = attempt.ip;
    tracing::warn!("a code of account {id} from {ip} is refused: {checked:?}");
    match guess {
        // It proves the secret, so it costs nothing, but it doesn't pass twice.
        Some(guess) if checked == Checked::Reused => app.budgets.refund(&guess),
        _ => slow_down(app, &subject).await,
    }
    Err(ApiError::Refused(attempt.refused, WRONG))
}

/// Counts a guess at an account's codes; with the guard off nothing is counted.
///
/// # Errors
///
/// When the budget is spent.
pub fn reserve_guess(app: &App, subject: &Subject, ip: &str) -> Result<Option<Guess>, ApiError> {
    if !app.settings.abuse_guard_enabled {
        return Ok(None);
    }
    let counted = app
        .budgets
        .reserve((subject.clone(), ip), &app.site().limits, Utc::now());
    counted
        .map(Some)
        .map_err(|wait| ApiError::Throttled(TOO_MANY, wait))
}

/// Uses a code up, if it is good. Counting the guess is the caller's.
///
/// # Errors
///
/// When the sealing key or the database fails, or the account's secret doesn't open.
pub async fn try_code(
    app: &App,
    id: i32,
    (code, kinds): (&str, Kinds),
) -> Result<Checked, ApiError> {
    let mut work = app.database.begin().await?;
    let Some(authenticator) = work.lock_authenticator(id).await? else {
        return Ok(Checked::Wrong);
    };
    if kinds == Kinds::WithRecovery && looks_like_recovery_code(code) {
        return spend_recovery_code(work, id, code).await;
    }
    let key = sealing_key(app, &mut work).await?;
    let sealed = Sealed {
        user_id: id,
        bytes: &authenticator.secret_enc,
    };
    let secret = open_sealed(&key, sealed).ok_or_else(|| {
        ApiError::Crash(format!(
            "the authenticator secret of account {id} doesn't open"
        ))
    })?;
    let Some(step) = matching_step(&secret, code, Utc::now()) else {
        return Ok(Checked::Wrong);
    };
    if authenticator.last_step.is_some_and(|last| step <= last) {
        return Ok(Checked::Reused);
    }
    work.use_step(id, step).await?;
    work.commit().await?;
    Ok(Checked::Accepted {
        recovery_left: None,
    })
}

async fn spend_recovery_code(mut work: Work, id: i32, code: &str) -> Result<Checked, ApiError> {
    let hash = recovery_code_hash(code);
    let Some(left) = work.spend_recovery_code((id, &hash), Utc::now()).await? else {
        return Ok(Checked::Wrong);
    };
    work.commit().await?;
    tracing::warn!("account {id} signed in with a recovery code; {left} left");
    Ok(Checked::Accepted {
        recovery_left: Some(left),
    })
}

/// The key that seals authenticator secrets. Its file is made the first time, but only while no
/// secret depends on it: a new key would open none of them, and lock every admin out.
///
/// # Errors
///
/// When the file is gone or can't be used.
pub async fn sealing_key(app: &App, work: &mut Work) -> Result<Vec<u8>, ApiError> {
    let broken = |error: SealingKeyError| ApiError::Crash(error.to_string());
    match app.settings.admin.sealing_key() {
        Err(error) if error.is_missing() && !work.has_sealed_secrets().await? => {
            let key = app.settings.admin.make_sealing_key().map_err(broken)?;
            let file = app.settings.admin.key_file.display();
            tracing::warn!("made the admin key file {file}: back it up apart from the database");
            Ok(key)
        }
        read => read.map_err(broken),
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.886353
+ Revised: 	2026/12/28 04:43:50.548802
*/

//! Turning an account's authenticator on, for whoever asks: the app's routes and the panel's pages.
//!
//! The new secret is kept sealed beside the account until a code from it proves that the
//! authenticator app has it. Only then is it the account's.

use chrono::Utc;
use renar_api_shared::{ApiError, App};
use renar_model_auth::{
    Sealed, matching_step, new_recovery_codes, new_secret, open_sealed, recovery_code_hash, seal,
    session_hash,
};
use renar_model_guard::Guess;
use renar_platform_database::{Setup, Work};

use crate::codes::sealing_key;
use crate::credentials::{Seen, slow_down, unchanged};

/// What the code that ends a set-up turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Enrolled {
    /// Right: the authenticator is on, and these are the recovery codes, shown once.
    Done(Vec<String>),
    /// Not one of the new secret's.
    Wrong,
    /// There is no new secret, or it doesn't open.
    Restart,
    /// The account is gone or has another password: whoever asks proved the old one.
    PasswordChanged,
}

/// Makes the secret to set up, in place of an earlier one.
///
/// # Errors
///
/// When the sealing key or the database fails.
pub async fn begin_enrolment(app: &App, id: i32) -> Result<String, ApiError> {
    let secret = new_secret();
    let mut work = app.database.begin().await?;
    let key = sealing_key(app, &mut work).await?;
    let sealed = seal(&key, id, &secret)
        .ok_or_else(|| ApiError::Crash("an authenticator secret can't be sealed".to_owned()))?;
    work.begin_setup(id, &sealed).await?;
    work.commit().await?;
    tracing::info!("account {id} began to set an authenticator up");
    Ok(secret)
}

/// Whoever ends a set-up: the account as they knew it, the code they typed, and the token of the app
/// they are signed in to, if it is one.
pub struct Enrolling<'a> {
    /// The account.
    pub seen: Seen<'a>,
    /// The code.
    pub code: &'a str,
    /// The token.
    pub token: Option<&'a str>,
}

/// Turns the new secret on with a code from it, and ends every session of the app from before but
/// the one that asks: whoever has one of those never showed a code. `guess` is the one the caller counted: it is
/// given back when there was nothing to check, stays when the code is wrong, and a right one
/// clears them all.
///
/// # Errors
///
/// When the sealing key or the database fails.
pub async fn finish_enrolment(
    app: &App,
    Enrolling { seen, code, token }: Enrolling<'_>,
    guess: Option<Guess>,
) -> Result<Enrolled, ApiError> {
    let id = seen.id;
    let unchecked = |outcome| {
        if let Some(guess) = &guess {
            app.budgets.refund(guess);
        }
        Ok(outcome)
    };
    let mut work = app.database.begin().await?;
    if unchanged(&mut work, seen).await?.is_none() {
        return unchecked(Enrolled::PasswordChanged);
    }
    let Some(secret) = pending_secret(app, &mut work, id).await? else {
        return unchecked(Enrolled::Restart);
    };
    let Some(step) = matching_step(&secret, code, Utc::now()) else {
        drop(work);
        if let Some(guess) = guess {
            slow_down(app, &guess.subject).await;
        }
        return Ok(Enrolled::Wrong);
    };
    work.finish_setup(id, step).await?;
    let kept = token.map(session_hash);
    let kept = kept.as_ref().map(<[u8; 32]>::as_slice);
    work.end_sessions(id, (Utc::now(), kept)).await?;
    let codes = replace_recovery_codes(&mut work, id).await?;
    work.commit().await?;
    if let Some(guess) = guess {
        app.budgets.clear(&guess.subject, &guess.ip);
    }
    tracing::warn!("account {id} turned its authenticator on");
    Ok(Enrolled::Done(codes))
}

/// The secret being set up, if there is one, it opens, and none is on already.
///
/// # Errors
///
/// When the sealing key or the database fails.
pub async fn pending_secret(
    app: &App,
    work: &mut Work,
    id: i32,
) -> Result<Option<String>, ApiError> {
    let setup = work.lock_setup(id).await?;
    let Some(Setup {
        secret_enc: None,
        pending_secret_enc: Some(sealed),
    }) = setup
    else {
        return Ok(None);
    };
    let key = sealing_key(app, work).await?;
    let sealed = Sealed {
        user_id: id,
        bytes: &sealed,
    };
    let secret = open_sealed(&key, sealed);
    if secret.is_none() {
        tracing::warn!("the set-up of account {id} is refused: its new secret doesn't open");
    }
    Ok(secret)
}

/// Makes an account's recovery codes anew; the older ones stop working. They are only ever shown
/// here.
///
/// # Errors
///
/// When the database fails.
pub async fn replace_recovery_codes(work: &mut Work, id: i32) -> Result<Vec<String>, ApiError> {
    let codes = new_recovery_codes();
    let hashes: Vec<String> = codes.iter().map(|code| recovery_code_hash(code)).collect();
    work.replace_recovery_codes(id, &hashes).await?;
    Ok(codes)
}

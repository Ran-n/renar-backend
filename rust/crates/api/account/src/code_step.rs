/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.052397
+ Revised: 	2026/12/25 14:35:49.052397
*/

//! `POST /auth/login/code`: the second step of a sign-in.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, App, Call, Fields};
use renar_model_auth::{
    Claimed, Sealed, Stage, fingerprint, looks_like_recovery_code, matching_step, open_sealed,
    read_challenge, recovery_code_hash, same_secret,
};
use renar_model_guard::{Guess, Subject};
use renar_platform_database::{Account, Authenticator, Work};

use crate::credentials::{TOO_MANY, slow_down};
use crate::login::{finish, may_sign_in};

const EXPIRED: ApiError = ApiError::Refused(
    StatusCode::UNAUTHORIZED,
    "This sign-in has expired; sign in again",
);
const WRONG: ApiError = ApiError::Refused(StatusCode::UNAUTHORIZED, "Wrong authenticator code");
const LONGEST_CHALLENGE: usize = 2048;
const LONGEST_CODE: usize = 32;

/// What a code turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Checked {
    /// Right.
    Accepted,
    /// Not one of the account's.
    Wrong,
    /// Right, but used before.
    Reused,
}

/// Finishes a sign-in with the challenge the password got and a code of the authenticator, or a
/// recovery code.
pub async fn login_code(mut call: Call) -> Answer {
    let mut fields = Fields::of(call.json().await?)?;
    let challenge = fields.text("challenge", LONGEST_CHALLENGE);
    let code = fields.text("code", LONGEST_CODE);
    fields.finish()?;
    let app = &call.app;
    let (claimed, account) = open(app, &challenge).await?;
    may_sign_in(app, &account)?;
    check(app, &account, (&code, &app.client_ip(&call.asked))).await?;
    if !app.spent.spend(&claimed, Utc::now()) {
        tracing::info!("a sign-in challenge is refused: another request used it first");
        return Err(EXPIRED);
    }
    finish(app, app.database.begin().await?, account.id).await
}

/// The account a challenge is for. A used one is refused before any code is looked at.
async fn open(app: &App, challenge: &str) -> Result<(Claimed, Account), ApiError> {
    let key = app.settings.secret_key.expose();
    let claimed = read_challenge(challenge, Stage::Code, (key, Utc::now())).map_err(|error| {
        tracing::info!("a sign-in challenge is refused: {error}");
        EXPIRED
    })?;
    if app.spent.contains(&claimed) {
        tracing::info!("a sign-in challenge is refused: it was used");
        return Err(EXPIRED);
    }
    let account = app
        .database
        .begin()
        .await?
        .account(claimed.user_id)
        .await?
        .ok_or(EXPIRED)?;
    let present = fingerprint(&account.password_hash, account.authenticator_version, key);
    if !same_secret(&claimed.fingerprint, &present) {
        let id = account.id;
        tracing::info!("the challenge of account {id} is refused: its password or codes changed");
        return Err(EXPIRED);
    }
    Ok((claimed, account))
}

/// Counts the guess, then checks the code.
async fn check(app: &App, account: &Account, (code, ip): (&str, &str)) -> Result<(), ApiError> {
    let subject = Subject::AuthenticatorCode(account.id);
    let guess = guess(app, &subject, ip)?;
    let checked = check_code(app, account.id, code).await?;
    if checked == Checked::Accepted {
        app.budgets.clear(&subject, ip);
        return Ok(());
    }
    tracing::warn!(
        "a code of account {} from {ip} is refused: {checked:?}",
        account.id
    );
    match guess {
        // It proves the secret, so it costs nothing, but it doesn't pass twice.
        Some(guess) if checked == Checked::Reused => app.budgets.refund(&guess),
        _ => slow_down(app, &subject).await,
    }
    Err(WRONG)
}

fn guess(app: &App, subject: &Subject, ip: &str) -> Result<Option<Guess>, ApiError> {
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

async fn check_code(app: &App, id: i32, code: &str) -> Result<Checked, ApiError> {
    let mut work = app.database.begin().await?;
    let Some(authenticator) = work.lock_authenticator(id).await? else {
        return Ok(Checked::Wrong);
    };
    if looks_like_recovery_code(code) {
        return spend_recovery_code(work, id, code).await;
    }
    let secret = open_secret(app, id, &authenticator)?;
    let Some(step) = matching_step(&secret, code, Utc::now()) else {
        return Ok(Checked::Wrong);
    };
    if authenticator.last_step.is_some_and(|last| step <= last) {
        return Ok(Checked::Reused);
    }
    work.use_step(id, step).await?;
    work.commit().await?;
    Ok(Checked::Accepted)
}

async fn spend_recovery_code(mut work: Work, id: i32, code: &str) -> Result<Checked, ApiError> {
    let hash = recovery_code_hash(code);
    let Some(left) = work.spend_recovery_code((id, &hash), Utc::now()).await? else {
        return Ok(Checked::Wrong);
    };
    work.commit().await?;
    tracing::warn!("account {id} signed in with a recovery code; {left} left");
    Ok(Checked::Accepted)
}

/// The secret the codes are made from.
fn open_secret(app: &App, id: i32, sealed: &Authenticator) -> Result<String, ApiError> {
    let key = app
        .settings
        .admin
        .sealing_key()
        .map_err(|error| ApiError::Crash(error.to_string()))?;
    let sealed = Sealed {
        user_id: id,
        bytes: &sealed.secret_enc,
    };
    let broken = || {
        ApiError::Crash(format!(
            "the authenticator secret of account {id} doesn't open"
        ))
    };
    open_sealed(&key, sealed).ok_or_else(broken)
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:17.032360
+ Revised: 	2026/12/25 20:36:49.026315
*/

//! `POST /auth/login/code`: the second step of a sign-in.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, App, Call, Text, json};
use renar_model_auth::{Claimed, Stage, fingerprint, read_challenge, same_secret};
use renar_platform_database::Account;

use crate::codes::{Attempt, Kinds, LONGEST_CODE, check_code};
use crate::login::{finish, may_sign_in};

/// What a challenge that is no longer good is answered with.
pub const EXPIRED: ApiError = ApiError::Refused(
    StatusCode::UNAUTHORIZED,
    "This sign-in has expired; sign in again",
);
const LONGEST_CHALLENGE: usize = 2048;

/// Finishes a sign-in with the challenge the password got and a code of the authenticator, or a
/// recovery code.
pub async fn login_code(mut call: Call) -> Answer {
    let mut fields = call.json().await?.fields();
    let challenge = fields.required("challenge", &Text::any().at_most(LONGEST_CHALLENGE));
    let code = fields.required("code", &Text::any().at_most(LONGEST_CODE));
    fields.finish()?;
    let app = &call.app;
    let (claimed, account) = open(app, &challenge, Stage::Code).await?;
    may_sign_in(app, &account)?;
    let attempt = Attempt {
        code: &code,
        ip: &app.client_ip(&call.asked),
        refused: StatusCode::UNAUTHORIZED,
        kinds: Kinds::WithRecovery,
    };
    check_code(app, account.id, attempt).await?;
    if !app.spent.spend(&claimed, Utc::now()) {
        tracing::info!("a sign-in challenge is refused: another request used it first");
        return Err(EXPIRED);
    }
    json(StatusCode::OK, &finish(app, &account, EXPIRED).await?)
}

/// The account a challenge is for. A used one is refused before any code is looked at.
///
/// # Errors
///
/// When it isn't good, for another step, used, or older than a change of the account's secrets.
pub async fn open(
    app: &App,
    challenge: &str,
    stage: Stage,
) -> Result<(Claimed, Account), ApiError> {
    let key = app.settings.secret_key.expose();
    let claimed = read_challenge(challenge, stage, (key, Utc::now())).map_err(|error| {
        tracing::info!("a sign-in challenge is refused: {error}");
        EXPIRED
    })?;
    if app.spent.contains(&claimed) {
        tracing::info!("a sign-in challenge is refused: it was used");
        return Err(EXPIRED);
    }
    let mut work = app.database.begin().await?;
    let account = work.account(claimed.user_id).await?.ok_or(EXPIRED)?;
    let present = fingerprint(&account.password_hash, account.authenticator_version, key);
    if !same_secret(&claimed.fingerprint, &present) {
        let id = account.id;
        tracing::info!("the challenge of account {id} is refused: its password or codes changed");
        return Err(EXPIRED);
    }
    Ok((claimed, account))
}

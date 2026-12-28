/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.253445
+ Revised: 	2026/12/28 04:43:50.715780
*/

//! `POST /auth/login`: the password step.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Text, json};
use renar_model_auth::{Challenge, Stage, access_token, fingerprint, issue_challenge};
use renar_platform_database::Account;
use serde::Serialize;

use crate::credentials::{BANNED, Typed, WRONG, authenticate, unchanged};

/// What the client must send as `grant_type` when it sends one.
const GRANT: &str = "password";

/// The token of a session, as every route that begins one gives it.
#[derive(Debug, Serialize)]
pub struct Token {
    access_token: String,
    token_type: &'static str,
}

impl Token {
    /// One for this account, good from `since` on.
    pub fn new(app: &App, id: i32, since: DateTime<Utc>) -> Self {
        let minutes = app.settings.access_token_expire_minutes;
        let key = app.settings.secret_key.expose();
        Self {
            access_token: access_token(id, key, (since, minutes)),
            token_type: "bearer",
        }
    }
}

#[derive(Serialize)]
struct StepMissing {
    detail: &'static str,
    challenge: String,
}

/// Signs in with a name or an address and a password. An account with an authenticator, or one
/// that must have one, gets a challenge for the step that is missing.
pub async fn login(mut call: Call) -> Answer {
    let mut form = call.form().await?;
    form.optional(
        "grant_type",
        &Text::any().like("^password$", |grant| grant == GRANT),
    );
    let name = form.required("username", &Text::any());
    let password = form.required("password", &Text::any());
    form.finish()?;
    let ip = call.app.client_ip(&call.asked);
    let account = authenticate(&call.app, Typed { name, password, ip }).await?;
    may_sign_in(&call.app, &account)?;
    let id = account.id;
    if account.authenticator_enabled {
        tracing::info!("the sign-in of account {id} waits for its authenticator code");
        return missing(&call.app, &account, Stage::Code);
    }
    if account.has_role {
        tracing::warn!("account {id} has a role and must set up an authenticator to sign in");
        return missing(&call.app, &account, Stage::Enrol);
    }
    json(StatusCode::OK, &finish(&call.app, &account, WRONG).await?)
}

fn missing(app: &App, account: &Account, stage: Stage) -> Answer {
    let key = app.settings.secret_key.expose();
    let fingerprint = &fingerprint(&account.password_hash, account.authenticator_version, key);
    let challenge = Challenge {
        user_id: account.id,
        stage,
        fingerprint,
    };
    let challenge = issue_challenge(challenge, key, Utc::now());
    let (status, detail) = match stage {
        Stage::Code => (StatusCode::UNAUTHORIZED, "code_required"),
        Stage::Enrol => (StatusCode::FORBIDDEN, "authenticator_required"),
    };
    json(status, &StepMissing { detail, challenge })
}

/// Whole days since a moment, rounded down also when it is still to come.
pub fn days_since(moment: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    (now - moment).num_seconds().div_euclid(24 * 60 * 60)
}

/// Refuses a banned account, and one whose address went unconfirmed for too long.
///
/// # Errors
///
/// The refusal: the app shows the confirmation screen for the second.
pub fn may_sign_in(app: &App, account: &Account) -> Result<(), ApiError> {
    if account.banned {
        return Err(ApiError::Refused(StatusCode::FORBIDDEN, BANNED));
    }
    let grace = i64::from(app.site().email_confirmation_grace_days);
    if !account.email_confirmed && days_since(account.created_at, Utc::now()) >= grace {
        return Err(ApiError::Refused(
            StatusCode::FORBIDDEN,
            "email_not_confirmed",
        ));
    }
    Ok(())
}

/// The last step of every sign-in: writes it down and gives the token.
///
/// # Errors
///
/// `refused` when the password or the authenticator was changed since `account` was read: it is the
/// old one that was proved, or none, and its session would outlive the change.
pub async fn finish(app: &App, account: &Account, refused: ApiError) -> Result<Token, ApiError> {
    let mut work = app.database.begin().await?;
    let (id, now) = (account.id, Utc::now());
    let present = unchanged(&mut work, account.into()).await?;
    let is_same = present
        .is_some_and(|present| present.authenticator_version == account.authenticator_version);
    if !is_same || !work.record_login((id, &account.password_hash), now).await? {
        tracing::info!(
            "the sign-in of account {id} is refused: its password or codes just changed"
        );
        return Err(refused);
    }
    work.commit().await?;
    Ok(Token::new(app, id, now))
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.253445
+ Revised: 	2026/12/25 14:35:49.253445
*/

//! `POST /auth/login`: the password step.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, Problem, json};
use renar_model_auth::{Challenge, Stage, access_token, fingerprint, issue_challenge};
use renar_platform_database::{Account, Work};
use serde::Serialize;

use crate::credentials::{BANNED, Typed, authenticate};

/// What the client must send as `grant_type` when it sends one.
const GRANT: &str = "password";

#[derive(Serialize)]
struct Token {
    access_token: String,
    token_type: &'static str,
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
    if let Some(grant) = form.optional("grant_type").filter(|grant| *grant != GRANT) {
        let msg = "String should match pattern '^password$'";
        let problem = Problem::new("string_pattern_mismatch", msg, grant.into());
        form.refuse(problem.at("grant_type").with("pattern", "^password$"));
    }
    let (name, password) = (form.required("username"), form.required("password"));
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
    finish(&call.app, call.app.database.begin().await?, id).await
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
/// When the database fails.
pub async fn finish(app: &App, mut work: Work, id: i32) -> Answer {
    work.record_login(id, Utc::now()).await?;
    work.commit().await?;
    let (key, minutes) = (
        &app.settings.secret_key,
        app.settings.access_token_expire_minutes,
    );
    let access_token = access_token(id, key.expose(), (Utc::now(), minutes));
    json(
        StatusCode::OK,
        &Token {
            access_token,
            token_type: "bearer",
        },
    )
}

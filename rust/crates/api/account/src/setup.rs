/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.856774
+ Revised: 	2026/12/28 04:43:50.923614
*/

//! Setting an authenticator up and managing it.
//!
//! The set-up takes a session, or the challenge of a sign-in that can't go on without one (an
//! account with a role). A session proves the password first, so a stolen token alone can't put
//! someone else's authenticator on the account. Confirming needs no more: only the secret made at
//! the beginning can be confirmed.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Text, bare, json};
use renar_model_auth::{Claimed, Stage, secret_link};
use renar_model_guard::Subject;
use renar_platform_database::Account;
use serde::Serialize;

use crate::code_step::{EXPIRED, open};
use crate::codes::{Attempt, Kinds, LONGEST_CODE, WRONG, check_code, reserve_guess};
use crate::credentials::{self, prove_password};
use crate::enrolment::{
    Enrolled, Enrolling, begin_enrolment, finish_enrolment, replace_recovery_codes,
};
use crate::login::{Token, finish, may_sign_in};

/// The longest password that is looked at.
const LONGEST_PASSWORD: usize = 128;

const fn refused(status: StatusCode, reason: &'static str) -> ApiError {
    ApiError::Refused(status, reason)
}

const ALREADY_ON: ApiError = refused(
    StatusCode::CONFLICT,
    "An authenticator is already on for this account",
);
const START_AGAIN: ApiError = refused(
    StatusCode::BAD_REQUEST,
    "Start the authenticator set-up again",
);
const NONE_ON: ApiError = refused(StatusCode::BAD_REQUEST, "This account has no authenticator");
const ROLE_KEEPS_IT: ApiError = refused(
    StatusCode::CONFLICT,
    "An account with a role must keep its authenticator",
);

#[derive(Serialize)]
struct NewSecret {
    secret: String,
    otpauth_uri: String,
}

#[derive(Serialize)]
struct Confirmed {
    recovery_codes: Vec<String>,
    /// Only when it finished a sign-in.
    #[serde(flatten)]
    token: Option<Token>,
}

#[derive(Serialize)]
struct Codes {
    recovery_codes: Vec<String>,
}

#[derive(Serialize)]
struct Status {
    enabled: bool,
    required: bool,
    recovery_codes_left: i64,
}

/// How a caller shows who they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// With a session.
    Session,
    /// With the challenge of a sign-in.
    Challenge,
}

async fn caller(call: &Call) -> Result<(Account, Shown), ApiError> {
    let app = &call.app;
    let token = App::bearer(&call.asked)?;
    if !Claimed::is_claimed_by(&token) {
        return Ok((app.signed_in(&call.asked).await?.1, Shown::Session));
    }
    let (_, account) = open(app, &token, Stage::Enrol).await?;
    may_sign_in(app, &account)?;
    Ok((account, Shown::Challenge))
}

/// The one field of a body that confirms something.
fn code_of(mut fields: Fields) -> Result<String, ApiError> {
    let code = fields.required("code", &Text::any().at_most(LONGEST_CODE));
    fields.finish()?;
    Ok(code)
}

/// `POST /auth/authenticator/begin`: a new secret, shown once. Nothing changes until a code from
/// it confirms it.
pub async fn begin(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (account, shown) = caller(&call).await?;
    let mut password = String::new();
    if let Some(mut fields) = sent.optional_fields() {
        let rule = Text::any().at_most(LONGEST_PASSWORD);
        password = fields.or("current_password", &rule, password);
        fields.finish()?;
    }
    if account.authenticator_enabled {
        return Err(ALREADY_ON);
    }
    let app = &call.app;
    if shown == Shown::Session {
        let ip = app.client_ip(&call.asked);
        prove_password(app, &account, (password, &ip), StatusCode::BAD_REQUEST).await?;
    }
    let secret = begin_enrolment(app, account.id).await?;
    let otpauth_uri = secret_link(&secret, &account.username);
    json(
        StatusCode::OK,
        &NewSecret {
            secret,
            otpauth_uri,
        },
    )
}

/// `POST /auth/authenticator/confirm`: turns the secret on with a code from it. Gives the recovery
/// codes, shown once, and a session when this ends a sign-in. A session that asks goes on with the
/// token it has, since the apps people have look for no other; every other one ends.
pub async fn confirm(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (account, shown) = caller(&call).await?;
    let code = code_of(sent.fields())?;
    let app = &call.app;
    // The password this began with may be changed meanwhile.
    let changed = match shown {
        Shown::Session => credentials::WRONG,
        Shown::Challenge => EXPIRED,
    };
    let bearer = App::bearer(&call.asked)?;
    let enrolling = Enrolling {
        seen: (&account).into(),
        code: &code,
        token: (shown == Shown::Session).then_some(&bearer),
    };
    let ip = app.client_ip(&call.asked);
    let recovery_codes = turn_on(app, enrolling, (&ip, changed)).await?;
    let token = match shown {
        Shown::Session => None,
        Shown::Challenge => {
            // As it is now: turning it on is one more change of the authenticator.
            let authenticator_version = account.authenticator_version + 1;
            let account = Account {
                authenticator_version,
                ..account
            };
            Some(finish(app, &account, EXPIRED).await?)
        }
    };
    let confirmed = Confirmed {
        recovery_codes,
        token,
    };
    json(StatusCode::OK, &confirmed)
}

/// A wrong code counts like a wrong code anywhere else; when there is nothing to confirm, none
/// was checked and none counts. `changed` is the answer when the account has another password by now.
async fn turn_on(
    app: &App,
    enrolling: Enrolling<'_>,
    (ip, changed): (&str, ApiError),
) -> Result<Vec<String>, ApiError> {
    let id = enrolling.seen.id;
    let guess = reserve_guess(app, &Subject::AuthenticatorCode(id), ip)?;
    match finish_enrolment(app, enrolling, guess).await? {
        Enrolled::Done(codes) => Ok(codes),
        Enrolled::Restart => Err(START_AGAIN),
        Enrolled::PasswordChanged => Err(changed),
        Enrolled::Wrong => {
            tracing::warn!("a set-up code of account {id} from {ip} is refused");
            Err(ApiError::Refused(StatusCode::BAD_REQUEST, WRONG))
        }
    }
}

/// `GET /auth/authenticator`: whether one is on, must be, and how many recovery codes are left.
pub async fn status(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let status = Status {
        enabled: account.authenticator_enabled,
        required: account.has_role,
        recovery_codes_left: work.recovery_codes_left(account.id).await?,
    };
    json(StatusCode::OK, &status)
}

/// The account of a session with an authenticator on, and the code its body has.
async fn managed(call: &mut Call) -> Result<(Account, String), ApiError> {
    let sent = call.json().await?;
    let (_, account) = call.app.signed_in(&call.asked).await?;
    let code = code_of(sent.fields())?;
    if account.authenticator_enabled {
        Ok((account, code))
    } else {
        Err(NONE_ON)
    }
}

async fn check(call: &Call, id: i32, code: &str) -> Result<(), ApiError> {
    let attempt = Attempt {
        code,
        ip: &call.app.client_ip(&call.asked),
        refused: StatusCode::BAD_REQUEST,
        kinds: Kinds::AppOnly,
    };
    check_code(&call.app, id, attempt).await
}

/// `POST /auth/authenticator/recovery-codes`: ten new recovery codes for a code; the old ones stop
/// working.
pub async fn new_codes(mut call: Call) -> Answer {
    let (account, code) = managed(&mut call).await?;
    check(&call, account.id, &code).await?;
    let mut work = call.app.database.begin().await?;
    let recovery_codes = replace_recovery_codes(&mut work, account.id).await?;
    work.commit().await?;
    tracing::warn!("account {} got new recovery codes", account.id);
    json(StatusCode::OK, &Codes { recovery_codes })
}

/// `POST /auth/authenticator/disable`: turns it off for a code, unless a role asks for it.
pub async fn disable(mut call: Call) -> Answer {
    let (account, code) = managed(&mut call).await?;
    if account.has_role {
        return Err(ROLE_KEEPS_IT);
    }
    check(&call, account.id, &code).await?;
    let mut work = call.app.database.begin().await?;
    work.clear_authenticator(account.id).await?;
    work.commit().await?;
    tracing::warn!("account {} turned its authenticator off", account.id);
    Ok(bare())
}

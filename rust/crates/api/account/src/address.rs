/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.059965
+ Revised: 	2026/12/28 06:30:04.247834
*/

//! Mending the address of an account that never confirmed one.
//!
//! It is replaced at once, without asking the present one, unlike the change of a confirmed
//! address: the one on file may be the mistake.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Email, Text, json};
use renar_model_auth::{email_key, normalize_email};
use renar_platform_database::{Account, EMAIL_INDEXES, Failure, Work};
use serde::Serialize;

use crate::codes::{Attempt, Kinds, LONGEST_CODE, check_code};
use crate::confirming::{Code, Purpose, Recipient, claim_send_slot, mail_code, typed};
use crate::credentials::{authenticate, hold};

const TAKEN: ApiError = ApiError::Refused(StatusCode::CONFLICT, "Email already taken");
const CONFIRMED: ApiError = ApiError::Refused(
    StatusCode::BAD_REQUEST,
    "Email already confirmed — use the profile email-change flow instead",
);

#[derive(Serialize)]
struct Changed {
    email: String,
}

/// Refuses an address for an account when another one has it. Another spelling of its own is
/// always free. The answer tells who has an account, so ask for it only with a send slot claimed:
/// that is what keeps somebody from trying many addresses.
///
/// # Errors
///
/// The refusal.
pub async fn require_free(work: &mut Work, account: &Account, email: &str) -> Result<(), ApiError> {
    let key = email_key(email);
    if key != account.email_key && work.email_is_taken(&key).await? {
        Err(TAKEN)
    } else {
        Ok(())
    }
}

/// An address another request took since the check.
fn taken_or_failed(failure: Failure) -> ApiError {
    if failure.is_duplicate_of(EMAIL_INDEXES) {
        TAKEN
    } else {
        failure.into()
    }
}

fn refuse_confirmed(account: &Account) -> Result<(), ApiError> {
    if account.email_confirmed || account.pending_email.is_some() {
        return Err(CONFIRMED);
    }
    Ok(())
}

async fn replace(app: &App, account: &Account, email: &str) -> Answer {
    refuse_confirmed(account)?;
    let code = Code::for_account(app, account.id).await?;
    let mut work = app.database.begin().await?;
    // The address may have been confirmed while the password was checked.
    let account = hold(&mut work, account).await?;
    refuse_confirmed(&account)?;
    let email = normalize_email(email);
    let key = email_key(&email);
    claim_send_slot(app, account.id)?;
    require_free(&mut work, &account, &email).await?;
    let replaced = work.replace_email(account.id, (&email, &key)).await;
    replaced.map_err(taken_or_failed)?;
    let code = Code::or_new(code, app).await?;
    let to = Recipient::unproven(account.id, email.clone());
    mail_code(app, work, to, (Purpose::Register, code)).await?;
    json(StatusCode::OK, &Changed { email })
}

/// `POST /auth/change-unconfirmed-email`: with a password, and the code of an account that has an
/// authenticator. Leaving the code out costs no guess: the app can't know that one is needed.
pub async fn change(mut call: Call) -> Answer {
    let mut fields = call.json().await?.fields();
    let typed = typed(&call, &mut fields);
    let email = fields.required("email", &Email);
    let code = fields.optional("code", &Text::any().at_most(LONGEST_CODE));
    fields.finish()?;
    let ip = typed.ip.clone();
    let account = authenticate(&call.app, typed).await?;
    if account.authenticator_enabled {
        let code = code.filter(|code| !code.is_empty());
        let missing = ApiError::Refused(StatusCode::UNAUTHORIZED, "code_required");
        let attempt = Attempt {
            code: &code.ok_or(missing)?,
            ip: &ip,
            refused: StatusCode::UNAUTHORIZED,
            kinds: Kinds::AppOnly,
        };
        check_code(&call.app, account.id, attempt).await?;
    }
    replace(&call.app, &account, &email).await
}

/// `POST /auth/change-unconfirmed-email-session`.
pub async fn change_session(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (_, account) = call.app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let email = fields.required("email", &Email);
    fields.finish()?;
    replace(&call.app, &account, &email).await
}

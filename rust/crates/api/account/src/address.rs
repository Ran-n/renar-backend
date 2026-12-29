/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.059965
+ Revised: 	2026/12/29 10:16:50.796626
*/

//! Mending the address of an account that never confirmed one.
//!
//! It is replaced at once, unlike a confirmed address, which stays until the new one is confirmed: the
//! one on file may be the mistake.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Email, Text, json};
use renar_model_auth::{email_key, normalize_email};
use renar_platform_database::{Account, EMAIL_INDEXES, Failure, Work};
use serde::Serialize;

use crate::codes::{Attempt, Kinds, LONGEST_CODE, check_code};
use crate::confirming::{Code, Purpose, Recipient, claim_send_slot, mail_code, typed};
use crate::credentials::{authenticate, hold};
use crate::owner::{Proof, Proven};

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

/// Gives an account that never confirmed an address another one at once. Its owner has proved who they are.
///
/// # Errors
///
/// When somebody else got it since [`require_free`], or the database fails.
pub async fn mend(work: &mut Work, id: i32, email: &str) -> Result<(), ApiError> {
    let replaced = work.replace_email(id, (email, &email_key(email))).await;
    replaced.map_err(taken_or_failed)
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

async fn replace(app: &App, (account, proven): (&Account, Proven), email: &str) -> Answer {
    refuse_confirmed(account)?;
    let code = Code::for_account(app, account.id).await?;
    let mut work = app.database.begin().await?;
    // The address may have been confirmed while the password was checked.
    let account = hold(&mut work, account).await?;
    refuse_confirmed(&account)?;
    proven.still_holds(&account)?;
    let email = normalize_email(email);
    claim_send_slot(app, account.id)?;
    require_free(&mut work, &account, &email).await?;
    mend(&mut work, account.id, &email).await?;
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
    replace(&call.app, (&account, Proven::now(&account)), &email).await
}

/// `POST /auth/change-unconfirmed-email-session`: with the password all the same, and the code.
pub async fn change_session(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (_, account) = call.app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let email = fields.required("email", &Email);
    let proof = Proof::read(&mut fields);
    fields.finish()?;
    refuse_confirmed(&account)?;
    let ip = call.app.client_ip(&call.asked);
    let proven = proof.check(&call.app, (&account, &ip)).await?;
    replace(&call.app, (&account, proven), &email).await
}

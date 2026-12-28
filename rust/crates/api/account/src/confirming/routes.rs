/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.433846
+ Revised: 	2026/12/28 06:30:04.506682
*/

//! The routes that take a code or mail a new one.
//!
//! Each comes twice. With a password, because an account that waited too long to confirm its
//! address can't get a token any more; it is the sign-in's own check, so it is no second way to
//! guess passwords. And with a session, for whoever is still signed in.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Fields, Text, empty, json};
use renar_platform_database::Account;
use serde::Serialize;

use super::claim::{confirm_code, require_still_free};
use super::{Code, Purpose, Recipient, claim_send_slot, mail_code};
use crate::credentials::{Typed, authenticate, hold};

const CODE_LENGTH: usize = 6;

#[derive(Serialize)]
struct Outcome {
    status: &'static str,
}

/// The name and the password at the head of a body, and the address they come from.
pub fn typed(call: &Call, fields: &mut Fields) -> Typed {
    Typed {
        name: fields.required("username", &Text::any()),
        password: fields.required("password", &Text::any()),
        ip: call.app.client_ip(&call.asked),
    }
}

fn code(fields: &mut Fields) -> String {
    fields.required("code", &Text::any().long(CODE_LENGTH, CODE_LENGTH))
}

async fn confirmed(app: &App, account: &Account, code: String) -> Answer {
    let status = confirm_code(app, account, code).await?;
    json(StatusCode::OK, &Outcome { status })
}

/// `POST /auth/confirm-email`.
pub async fn confirm(mut call: Call) -> Answer {
    let mut fields = call.json().await?.fields();
    let typed = typed(&call, &mut fields);
    let code = code(&mut fields);
    fields.finish()?;
    let account = authenticate(&call.app, typed).await?;
    confirmed(&call.app, &account, code).await
}

/// `POST /auth/confirm-email-session`.
pub async fn confirm_session(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (_, account) = call.app.signed_in(&call.asked).await?;
    let mut fields = sent.fields();
    let code = code(&mut fields);
    fields.finish()?;
    confirmed(&call.app, &account, code).await
}

/// Refuses an account with nothing left to confirm. One waved through may still prove its address.
fn refuse_confirmed(account: &Account) -> Result<(), ApiError> {
    let is_proven = account.email_confirmed && !account.email_confirmation_bypassed;
    if is_proven && account.pending_email.is_none() {
        let reason = "Email already confirmed";
        return Err(ApiError::Refused(StatusCode::BAD_REQUEST, reason));
    }
    Ok(())
}

/// Mails a new code for whatever waits to be confirmed.
async fn mail_again(app: &App, account: &Account) -> Answer {
    refuse_confirmed(account)?;
    let code = Code::for_account(app, account.id).await?;
    let mut work = app.database.begin().await?;
    // The code must go to the address the account has, or is moving to, when it is stored.
    let account = hold(&mut work, account).await?;
    refuse_confirmed(&account)?;
    claim_send_slot(app, account.id)?;
    let (purpose, to) = match &account.pending_email {
        None => (Purpose::Register, Recipient::present(&account)),
        Some(pending) => {
            let newest = work.newest_code_purpose(account.id).await?;
            if newest.as_deref() == Some(Purpose::ChangeConfirm.name()) {
                work = require_still_free(work, (&account, pending)).await?;
                let to = Recipient::unproven(account.id, pending.clone());
                (Purpose::ChangeConfirm, to)
            } else {
                (Purpose::ChangeAuthorize, Recipient::present(&account))
            }
        }
    };
    let code = Code::or_new(code, app).await?;
    mail_code(app, work, to, (purpose, code)).await?;
    Ok(empty())
}

/// `POST /auth/resend-confirmation`.
pub async fn resend(mut call: Call) -> Answer {
    let mut fields = call.json().await?.fields();
    let typed = typed(&call, &mut fields);
    fields.finish()?;
    let account = authenticate(&call.app, typed).await?;
    mail_again(&call.app, &account).await
}

/// `POST /auth/resend-confirmation-session`.
pub async fn resend_session(call: Call) -> Answer {
    let (_, account) = call.app.signed_in(&call.asked).await?;
    mail_again(&call.app, &account).await
}

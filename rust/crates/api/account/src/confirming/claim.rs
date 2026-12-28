/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.314536
+ Revised: 	2026/12/28 06:30:04.433254
*/

//! What a right code does.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{ApiError, App, aside};
use renar_model_auth::{email_key, password_fits};
use renar_platform_database::{Account, EMAIL_INDEXES, Work};

use super::{Code, Purpose, Recipient, mail_code};
use crate::address::require_free;
use crate::credentials::hold;

/// Guesses at one code. After them it is spent, however long it was good for.
const MOST_GUESSES: i32 = 8;

const fn refused(reason: &'static str) -> ApiError {
    ApiError::Refused(StatusCode::BAD_REQUEST, reason)
}

const NOTHING_PENDING: ApiError = refused("No confirmation is pending");

/// Uses up the account's newest code, if `code` is it, and gives its purpose. The code's row stays
/// locked while the guess is checked, so guesses sent at once each count.
async fn claim(
    work: &mut Work,
    id: i32,
    code: String,
) -> Result<Result<String, ApiError>, ApiError> {
    let Some(mailed) = work.lock_newest_code(id).await? else {
        return Ok(Err(NOTHING_PENDING));
    };
    if mailed.expires_at < Utc::now() {
        return Ok(Err(refused("Code has expired — request a new one")));
    }
    if mailed.attempts >= MOST_GUESSES {
        work.use_code(mailed.id).await?;
        return Ok(Err(refused("Too many attempts — request a new code")));
    }
    let hash = mailed.code_hash;
    if !aside(move || password_fits(&code, &hash)).await? {
        work.count_wrong_code(mailed.id).await?;
        return Ok(Err(refused("Incorrect code")));
    }
    work.use_code(mailed.id).await?;
    Ok(Ok(mailed.purpose))
}

/// Takes a code and does what it was mailed for. Gives how far the confirmation is.
///
/// The account is held from before the code is looked for until all is done, as by everyone who
/// changes its addresses or mails a code. A change of address voids the codes of the one before,
/// so a code that is found here was mailed for the address the account has now.
///
/// # Errors
///
/// When the code isn't good, or the new address was taken meanwhile.
pub async fn confirm_code(
    app: &App,
    account: &Account,
    code: String,
) -> Result<&'static str, ApiError> {
    let id = account.id;
    // Whoever is moving to another address may be about to get a code there.
    let next = match account.pending_email {
        Some(_) => Some(Code::new(app).await?),
        None => None,
    };
    let mut work = app.database.begin().await?;
    let account = hold(&mut work, account).await?;
    let purpose = match claim(&mut work, id, code).await? {
        Ok(purpose) => purpose,
        Err(refusal) => {
            // The guess stays counted.
            work.commit().await?;
            return Err(refusal);
        }
    };
    match Purpose::named(&purpose) {
        Some(Purpose::Register) => {
            work.confirm_email(id).await?;
            finish(work, id).await
        }
        Some(Purpose::ChangeAuthorize) => {
            // The present address agreed. The new one must still prove itself.
            let to = account.pending_email.clone().ok_or(NOTHING_PENDING)?;
            let work = require_still_free(work, (&account, &to)).await?;
            let next = Code::or_new(next, app).await?;
            let to = Recipient::unproven(id, to);
            mail_code(app, work, to, (Purpose::ChangeConfirm, next)).await?;
            Ok("change_pending_new_email")
        }
        Some(Purpose::ChangeConfirm) => {
            let to = account.pending_email.ok_or(NOTHING_PENDING)?;
            move_address(app, work, (id, &to)).await
        }
        None => {
            tracing::error!("a code of account {id} has the unknown purpose {purpose:?}");
            Err(refused("Unknown confirmation purpose"))
        }
    }
}

async fn finish(mut work: Work, id: i32) -> Result<&'static str, ApiError> {
    if work.claim_tester_perks(id).await? {
        tracing::info!("account {id} got the tester's perks");
    }
    work.commit().await?;
    Ok("confirmed")
}

/// Swaps the new address in. If another account took it meanwhile, the change can never end, so it
/// is called off rather than left to fail with every code.
async fn move_address(
    app: &App,
    mut work: Work,
    (id, to): (i32, &str),
) -> Result<&'static str, ApiError> {
    match work.finish_email_change(id, (to, &email_key(to))).await {
        Ok(()) => finish(work, id).await,
        Err(failure) if failure.is_duplicate_of(EMAIL_INDEXES) => {
            drop(work);
            let mut work = app.database.begin().await?;
            cancel_change(&mut work, id).await?;
            work.commit().await?;
            let taken = "Email already taken";
            Err(ApiError::Refused(StatusCode::CONFLICT, taken))
        }
        Err(failure) => Err(failure.into()),
    }
}

/// Refuses to mail anything to the address an account is moving to once another account has it: that
/// move can never end, and its codes would only use up what the owner of the address gets. So it is
/// called off, which is kept. Gives the transaction back when the address is free.
///
/// # Errors
///
/// The refusal, or the database's failure.
pub async fn require_still_free(
    mut work: Work,
    (account, to): (&Account, &str),
) -> Result<Work, ApiError> {
    let Err(refusal) = require_free(&mut work, account, to).await else {
        return Ok(work);
    };
    if matches!(refusal, ApiError::Refused(..)) {
        cancel_change(&mut work, account.id).await?;
        work.commit().await?;
        tracing::info!(
            "account {} moves nowhere: the address was taken",
            account.id
        );
    }
    Err(refusal)
}

/// Forgets the address an account was moving to, and the codes that could have ended the move.
///
/// # Errors
///
/// When the database fails.
pub async fn cancel_change(work: &mut Work, id: i32) -> Result<(), ApiError> {
    work.set_pending_email(id, None).await?;
    Ok(work.void_codes(id, &Purpose::CHANGE).await?)
}

/// Forgets every code mailed to an account, and the address it was moving to, once its address was
/// written anew: a code proves the address it was mailed to, never the one that came after.
///
/// # Errors
///
/// When the database fails.
pub async fn forget_codes(work: &mut Work, id: i32) -> Result<(), ApiError> {
    cancel_change(work, id).await?;
    Ok(work.void_codes(id, &[Purpose::Register.name()]).await?)
}

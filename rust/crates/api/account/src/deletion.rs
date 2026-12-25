/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.488017
+ Revised: 	2026/12/25 15:41:03.041472
*/

//! Asking for an account's deletion, and calling it off. The account stays usable for the days of
//! `deletion_grace_days`; signing in again calls it off too.
//!
//! The web page is for people without the app: the app stores ask for one.

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, App, Call, Text, empty, json, page};
use renar_platform_database::Account;

use crate::codes::{Attempt, Kinds, check_code};
use crate::confirming::typed;
use crate::credentials::{Typed, authenticate};
use crate::me::account_as_stored;
use crate::pages::{deletion_done, deletion_form};

/// Begins the days of grace.
async fn request(app: &App, account: &Account) -> Result<(), ApiError> {
    let mut work = app.database.begin().await?;
    if account.has_role && work.is_last_admin(account.id).await? {
        let name = &account.username;
        return Err(ApiError::Explained(
            StatusCode::CONFLICT,
            format!("{name}: it is the last admin account; grant another admin first"),
        ));
    }
    work.set_deletion(account.id, Some(Utc::now())).await?;
    work.commit().await?;
    tracing::info!("the deletion of account {} was asked for", account.id);
    Ok(())
}

/// `DELETE /auth/me`.
pub async fn ask(call: Call) -> Answer {
    let (_, account) = call.app.signed_in(&call.asked).await?;
    request(&call.app, &account).await?;
    Ok(empty())
}

/// `POST /auth/me/cancel-deletion`.
pub async fn cancel(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    work.set_deletion(account.id, None).await?;
    work.commit().await?;
    tracing::info!("the deletion of account {} was called off", account.id);
    json(
        StatusCode::OK,
        &account_as_stored(&call.app, account.id).await?,
    )
}

/// `GET /auth/account-deletion`: the web page.
pub async fn show(_: Call) -> Answer {
    Ok(page(deletion_form(None)))
}

/// Asks for a code only once the password is right, so the page tells nobody which accounts have
/// an authenticator.
async fn ask_with_password(app: &App, typed: Typed, code: &str) -> Result<(), ApiError> {
    let ip = typed.ip.clone();
    let account = authenticate(app, typed).await?;
    if account.authenticator_enabled {
        let attempt = Attempt {
            code,
            ip: &ip,
            refused: StatusCode::UNAUTHORIZED,
            kinds: Kinds::AppOnly,
        };
        check_code(app, account.id, attempt).await?;
    }
    request(app, &account).await
}

/// `POST /auth/account-deletion`: the page's form. A refusal is told in the page.
pub async fn submit(mut call: Call) -> Answer {
    let mut form = call.form().await?;
    let typed = typed(&call, &mut form);
    let code = form.or("code", &Text::any(), String::new());
    form.finish()?;
    let html = match ask_with_password(&call.app, typed, &code).await {
        Ok(()) => deletion_done(),
        Err(ApiError::Refused(_, reason) | ApiError::Throttled(reason, _)) => {
            tracing::info!("a deletion asked for on the web is refused: {reason}");
            deletion_form(Some(reason))
        }
        Err(ApiError::Explained(_, reason)) => deletion_form(Some(&reason)),
        Err(failed) => return Err(failed),
    };
    Ok(page(html))
}

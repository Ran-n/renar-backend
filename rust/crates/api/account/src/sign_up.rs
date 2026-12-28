/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.917431
+ Revised: 	2026/12/28 06:30:04.646290
*/

//! Making an account.

mod free;

use axum::http::StatusCode;
use chrono::Utc;
use renar_api_shared::{Answer, ApiError, App, Call, Email, Fields, Flag, Text, json, not_kept};
use renar_model_auth::{email_key, normalize_email, username_key};
use renar_platform_database::{IDENTITY_INDEXES, Invite, NewAccount, SiteSettings, Work};
use serde::Serialize;

use crate::confirming::{Code, Purpose, Recipient, mail_code};
use crate::credentials::{hashed, new_password};
use crate::human;
use crate::me::account_as_stored;

pub use free::{available, name_is_held, new_username};

#[derive(Serialize)]
struct Status {
    registration_open: bool,
    invite_only: bool,
    turnstile_site_key: Option<String>,
    email_confirmation_enabled: bool,
}

/// What someone who signs up sends.
struct Form {
    username: String,
    email: String,
    password: String,
    invite_code: Option<String>,
    turnstile_token: String,
    accepts_terms: bool,
}

/// A refusal, logged without what the visitor typed.
fn refused(status: StatusCode, reason: &'static str) -> ApiError {
    tracing::info!("a sign-up is refused: {reason}");
    ApiError::Refused(status, reason)
}

fn taken() -> ApiError {
    refused(StatusCode::CONFLICT, "Username or email already taken")
}

/// `GET /auth/registration-status`: what the sign-up screen must show before anything is typed.
/// Nobody may keep the answer, or an admin's change would reach some phones hours late.
pub async fn status(call: Call) -> Answer {
    let site = call.app.site();
    let site_key = human::keys(&call, &site).site_key;
    let status = Status {
        registration_open: site.registration_open,
        invite_only: site.invite_only,
        turnstile_site_key: (site.turnstile_enabled && !site_key.is_empty()).then_some(site_key),
        email_confirmation_enabled: site.email_confirmation_enabled,
    };
    json(StatusCode::OK, &status).map(not_kept)
}

fn read(mut fields: Fields) -> Result<Form, ApiError> {
    let form = Form {
        username: fields.required("username", &new_username()),
        email: fields.required("email", &Email),
        password: fields.required("password", &new_password()),
        invite_code: fields.optional("invite_code", &Text::trimmed().nullable()),
        turnstile_token: fields.or("turnstile_token", &Text::any(), String::new()),
        accepts_terms: fields.or("accepts_terms", &Flag, false),
    };
    fields.finish()?;
    Ok(form)
}

async fn may_sign_up(call: &Call, site: &SiteSettings, form: &Form) -> Result<(), ApiError> {
    if !site.registration_open {
        return Err(refused(
            StatusCode::FORBIDDEN,
            "Registration is currently closed",
        ));
    }
    if !form.accepts_terms {
        return Err(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "You must accept the Terms of Service",
        ));
    }
    if !human::is_person(call, site, &form.turnstile_token).await? {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "Human verification failed — please try again",
        ));
    }
    Ok(())
}

/// The invite to use, which stays locked until the transaction ends. None when nobody needs one.
async fn invite(
    work: &mut Work,
    (site, code): (&SiteSettings, Option<&str>),
) -> Result<Option<Invite>, ApiError> {
    if !site.invite_only {
        return Ok(None);
    }
    let refused = |reason| refused(StatusCode::BAD_REQUEST, reason);
    let code = code.filter(|code| !code.is_empty());
    let code = code.ok_or_else(|| refused("An invite code is required to register"))?;
    let invite = work.lock_invite(code).await?;
    let invite = invite
        .filter(|invite| !invite.revoked)
        .ok_or_else(|| refused("Invalid invite code"))?;
    if invite.expires_at.is_some_and(|end| end <= Utc::now()) {
        return Err(refused("Invite code has expired"));
    }
    if invite.max_uses.is_some_and(|most| invite.uses >= most) {
        return Err(refused("Invite code has been fully used"));
    }
    Ok(Some(invite))
}

/// `POST /auth/register`: makes an account and mails the code that confirms its address.
pub async fn register(mut call: Call) -> Answer {
    let form = read(call.json().await?.fields())?;
    let app = &call.app;
    let site = app.site();
    may_sign_up(&call, &site, &form).await?;
    let (who, code) = (Identity::of(&form), form.invite_code.as_deref());
    let mut work = app.database.begin().await?;
    invite(&mut work, (&site, code)).await?;
    who.require_free(app, &mut work).await?;
    drop(work);
    // Making it takes long: nobody else who signs up with the invite waits for it. So all of that is
    // looked at again.
    let hash = hashed(app, form.password.clone()).await?;
    let mailed = if site.email_confirmation_enabled {
        Some(Code::new(app).await?)
    } else {
        None
    };
    let mut work = app.database.begin().await?;
    let invite = invite(&mut work, (&site, code)).await?;
    who.require_free(app, &mut work).await?;
    let id = add(app, &mut work, (&form, &who, &hash)).await?;
    if let Some(invite) = &invite {
        work.use_invite(invite.id, Utc::now()).await?;
    }
    // An address that can't be mailed another code today gets no account that waits for one.
    match mailed {
        Some(code) => {
            let to = Recipient::unproven(id, who.email);
            mail_code(app, work, to, (Purpose::Register, code)).await?;
        }
        None => work.commit().await?,
    }
    let invite = invite.map(|invite| invite.id);
    tracing::info!("account {id} was made, with invite {invite:?}");
    json(StatusCode::CREATED, &account_as_stored(app, id).await?)
}

/// What no two accounts share.
struct Identity {
    username_key: String,
    email: String,
    email_key: String,
}

impl Identity {
    fn of(form: &Form) -> Self {
        let email = normalize_email(&form.email);
        Self {
            username_key: username_key(&form.username),
            email_key: email_key(&email),
            email,
        }
    }

    async fn require_free(&self, app: &App, work: &mut Work) -> Result<(), ApiError> {
        let name = (self.username_key.as_str(), None);
        if work.email_is_taken(&self.email_key).await? || name_is_held(app, work, name).await? {
            return Err(taken());
        }
        Ok(())
    }
}

async fn add(
    app: &App,
    work: &mut Work,
    (form, who, password_hash): (&Form, &Identity, &str),
) -> Result<i32, ApiError> {
    let new = NewAccount {
        username: &form.username,
        username_key: &who.username_key,
        email: &who.email,
        email_key: &who.email_key,
        password_hash,
        is_waved_through: !app.site().email_confirmation_enabled,
        terms_accepted_at: Some(Utc::now()),
    };
    work.add_account(&new).await.map_err(|failure| {
        // Another request took it since the check.
        if failure.is_duplicate_of(IDENTITY_INDEXES) {
            taken()
        } else {
            failure.into()
        }
    })
}

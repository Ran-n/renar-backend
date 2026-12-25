/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.721440
+ Revised: 	2026/12/25 19:45:10.978714
*/

//! `PATCH /auth/profile`: the owner changes how the account is called, reached and shown.
//!
//! All or nothing: every refusal comes before the one commit.

mod restoring;
mod wishes;

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, App, Call, Upload, json};
use renar_model_auth::{NameProblem, normalize_email, username_key};
use renar_platform_database::{Account, Failure, NAME_INDEXES, OwnPicture, Work};

use crate::address::require_free;
use crate::confirming::{Purpose, cancel_change, claim_send_slot, mail_code};
use crate::me::account_as_stored;
use crate::sign_up::name_is_held;
pub use restoring::restored_preferences;
use wishes::Wishes;

const NAME_TAKEN: ApiError = ApiError::Refused(StatusCode::CONFLICT, "Username already taken");

/// Changes what the body names and leaves the rest.
pub async fn update(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let app = &call.app;
    let (mut work, account) = app.signed_in(&call.asked).await?;
    let wishes = Wishes::read(sent.fields())?;
    wishes.require_premium(&account, &app.site().perks)?;
    rename(app, &mut work, (&account, wishes.username.as_deref())).await?;
    let is_moving = move_address(app, &mut work, (&account, &wishes)).await?;
    let is_shown_elsewhere = wishes.is_shown_elsewhere;
    let taken_down = [
        hang(
            app,
            &mut work,
            (&account, OwnPicture::Avatar),
            wishes.avatar,
        )
        .await?,
        hang(
            app,
            &mut work,
            (&account, OwnPicture::Background),
            wishes.background,
        )
        .await?,
    ];
    work.save_preferences(account.id, &wishes.preferences)
        .await?;
    if is_moving {
        let to = (account.id, account.email);
        mail_code(app, work, to, Purpose::ChangeAuthorize).await?;
    } else {
        work.commit().await?;
    }
    app.drop_pictures(taken_down.into_iter().flatten()).await;
    let answer = json(StatusCode::OK, &account_as_stored(app, account.id).await?);
    if is_shown_elsewhere {
        app.events.publish(account.id, "settings_changed");
    }
    answer
}

/// Another spelling of one's own name is always free.
async fn rename(
    app: &App,
    work: &mut Work,
    (account, wished): (&Account, Option<&str>),
) -> Result<(), ApiError> {
    let Some(name) = wished.filter(|name| *name != account.username) else {
        return Ok(());
    };
    if let Some(problem) = NameProblem::of(name) {
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        return Err(ApiError::Explained(status, problem.to_string()));
    }
    let key = username_key(name);
    if key != account.username_key && name_is_held(app, work, &key).await? {
        return Err(NAME_TAKEN);
    }
    let renamed = work.rename(account.id, (name, &key)).await;
    renamed.map_err(|failure: Failure| {
        if failure.is_duplicate_of(NAME_INDEXES) {
            NAME_TAKEN
        } else {
            failure.into()
        }
    })
}

/// Begins a move to another address, or calls one off when the present address is all that was
/// sent: the app's "Save changes" sends every field, the untouched address too. Whether a code
/// must be mailed: the address itself stays until the present one agrees and the new one proves
/// itself.
async fn move_address(
    app: &App,
    work: &mut Work,
    (account, wishes): (&Account, &Wishes),
) -> Result<bool, ApiError> {
    let Some(email) = wishes.email.as_deref().map(normalize_email) else {
        return Ok(false);
    };
    if email == account.email {
        if wishes.is_only_email {
            cancel_change(work, account.id).await?;
        }
        return Ok(false);
    }
    require_free(work, &email).await?;
    claim_send_slot(app, account.id)?;
    cancel_change(work, account.id).await?;
    work.set_pending_email(account.id, Some(&email)).await?;
    Ok(true)
}

/// Hangs up a picture, or takes one down for an empty upload. Gives the picture it replaced.
async fn hang(
    app: &App,
    work: &mut Work,
    (account, which): (&Account, OwnPicture),
    upload: Option<Upload>,
) -> Result<Option<i32>, ApiError> {
    let Some(upload) = upload else {
        return Ok(None);
    };
    let new = if upload.base64.is_empty() {
        None
    } else {
        let bytes = app.read_upload(upload).await?;
        Some(app.keep_picture(work, (bytes, None)).await?)
    };
    let old = match which {
        OwnPicture::Avatar => account.avatar_id,
        OwnPicture::Background => account.background_id,
    };
    work.set_own_picture(account.id, which, new).await?;
    Ok(old.filter(|old| Some(*old) != new))
}

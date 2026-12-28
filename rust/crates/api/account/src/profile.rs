/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.721440
+ Revised: 	2026/12/28 04:43:50.857163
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
use crate::confirming::{Code, Purpose, cancel_change, claim_send_slot, mail_code};
use crate::credentials::{WRONG, hold};
use crate::me::account_as_stored;
use crate::sign_up::name_is_held;
pub use restoring::restored_preferences;
use wishes::Wishes;

const NAME_TAKEN: ApiError = ApiError::Refused(StatusCode::CONFLICT, "Username already taken");

/// What becomes of one of the account's two pictures.
enum Change {
    /// It stays as it is.
    None,
    /// It is taken down.
    TakeDown,
    /// This one is hung up.
    HangUp(Vec<u8>),
}

impl Change {
    /// Reads an upload; an empty one takes the picture down. This takes long, so it is done
    /// before the transaction begins.
    async fn of((app, user_id): (&App, i32), upload: Option<Upload>) -> Result<Self, ApiError> {
        Ok(match upload {
            None => Self::None,
            Some(upload) if upload.base64.is_empty() => Self::TakeDown,
            Some(upload) => Self::HangUp(app.read_upload(user_id, upload).await?),
        })
    }
}

/// Refuses what the account may not have, and one name too many: the answer will tell whether that is
/// free. The app sends the present name with every change, which tells nothing.
fn let_wish(call: &Call, (account, wishes): (&Account, &Wishes)) -> Result<(), ApiError> {
    wishes.require_premium(account, &call.app.site().perks)?;
    let name = wishes.username.as_deref();
    if name.is_some_and(|name| username_key(name) != account.username_key) {
        call.app.count_name_look(&call.asked)?;
    }
    Ok(())
}

/// Changes what the body names and leaves the rest.
pub async fn update(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let app = &call.app;
    let (work, account) = app.signed_in(&call.asked).await?;
    drop(work);
    let mut wishes = Wishes::read(sent.fields())?;
    let_wish(&call, (&account, &wishes))?;
    let avatar = Change::of((app, account.id), wishes.avatar.take()).await?;
    let background = Change::of((app, account.id), wishes.background.take()).await?;
    let code = code_to_move(app, (&account, &wishes)).await?;
    let mut work = app.database.begin().await?;
    let account = present(&mut work, (&account, &wishes)).await?;
    rename(app, &mut work, (&account, wishes.username.as_deref())).await?;
    let is_moving = move_address(app, &mut work, (&account, &wishes)).await?;
    let taken_down = [
        hang(app, &mut work, (&account, OwnPicture::Avatar), avatar).await?,
        hang(
            app,
            &mut work,
            (&account, OwnPicture::Background),
            background,
        )
        .await?,
    ];
    work.save_preferences(account.id, &wishes.preferences)
        .await?;
    if is_moving {
        let to = (account.id, account.email);
        let code = Code::or_new(code, app).await?;
        mail_code(app, work, to, (Purpose::ChangeAuthorize, code)).await?;
    } else {
        work.commit().await?;
    }
    app.drop_pictures(taken_down.into_iter().flatten()).await;
    let answer = json(StatusCode::OK, &account_as_stored(app, account.id).await?);
    if wishes.is_shown_elsewhere {
        app.events.publish(account.id, "settings_changed");
    }
    answer
}

/// The account as it is by now. Only another address needs it held, and the password it had: the
/// rest is written over whatever is there.
async fn present(
    work: &mut Work,
    (seen, wishes): (&Account, &Wishes),
) -> Result<Account, ApiError> {
    if wishes.email.is_some() {
        return hold(work, seen).await;
    }
    work.account(seen.id).await?.ok_or(WRONG)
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
    let name_held = (key.as_str(), Some(account.id));
    if key != account.username_key && name_is_held(app, work, name_held).await? {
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

/// The address the owner wants instead of the present one, as it would be stored.
fn new_address(account: &Account, wishes: &Wishes) -> Option<String> {
    let email = wishes.email.as_deref().map(normalize_email);
    email.filter(|email| *email != account.email)
}

/// The code that a move to another address will need, if one is wanted.
async fn code_to_move(
    app: &App,
    (account, wishes): (&Account, &Wishes),
) -> Result<Option<Code>, ApiError> {
    match new_address(account, wishes) {
        Some(_) => Code::for_account(app, account.id).await,
        None => Ok(None),
    }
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
    let Some(email) = new_address(account, wishes) else {
        if wishes.is_only_email {
            cancel_change(work, account.id).await?;
        }
        return Ok(false);
    };
    claim_send_slot(app, account.id)?;
    require_free(work, account, &email).await?;
    cancel_change(work, account.id).await?;
    work.set_pending_email(account.id, Some(&email)).await?;
    Ok(true)
}

/// Hangs up a picture, or takes one down. Gives the picture it replaced.
async fn hang(
    app: &App,
    work: &mut Work,
    (account, which): (&Account, OwnPicture),
    change: Change,
) -> Result<Option<i32>, ApiError> {
    let new = match change {
        Change::None => return Ok(None),
        Change::TakeDown => None,
        Change::HangUp(read) => Some(app.keep_picture(work, (read, None)).await?),
    };
    let old = match which {
        OwnPicture::Avatar => account.avatar_id,
        OwnPicture::Background => account.background_id,
    };
    work.set_own_picture(account.id, which, new).await?;
    Ok(old.filter(|old| Some(*old) != new))
}

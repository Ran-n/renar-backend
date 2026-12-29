/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.721440
+ Revised: 	2026/12/29 10:16:50.831950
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

use crate::address::{mend, require_free};
use crate::confirming::{
    Code, Purpose, Recipient, cancel_change, check_day, claim_send_slot, mail_code,
};
use crate::credentials::{WRONG, hold};
use crate::me::account_as_stored;
use crate::owner::{PASSWORD_NEEDED, Proof, Proven};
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
    let ip = app.client_ip(&call.asked);
    let proof = std::mem::take(&mut wishes.proof);
    let moving = Moving::begin(app, (&account, &wishes), (proof, &ip)).await?;
    let avatar = Change::of((app, account.id), wishes.avatar.take()).await?;
    let background = Change::of((app, account.id), wishes.background.take()).await?;
    let id = account.id;
    let wanted = Wanted {
        wishes,
        avatar,
        background,
        moving,
    };
    // To its end: a picture is a file, which no transaction takes back.
    app.to_the_end(change(app.clone(), account, wanted)).await?;
    json(StatusCode::OK, &account_as_stored(app, id).await?)
}

/// What a request wants, as far as that is known without holding the account.
struct Wanted {
    wishes: Wishes,
    avatar: Change,
    background: Change,
    /// What a move to another address needs.
    moving: Option<Moving>,
}

/// What a move to another address needs, all of which takes long: the owner's proof, and the code for
/// that address, unless the account had too many.
struct Moving {
    proven: Proven,
    code: Option<Code>,
}

impl Moving {
    /// Asks for the proof, if another address is wanted.
    async fn begin(
        app: &App,
        (account, wishes): (&Account, &Wishes),
        (proof, ip): (Proof, &str),
    ) -> Result<Option<Self>, ApiError> {
        if new_address(account, wishes).is_none() {
            return Ok(None);
        }
        Ok(Some(Self {
            proven: proof.check(app, (account, ip)).await?,
            code: Code::for_account(app, account.id).await?,
        }))
    }
}

/// Writes all of it down, or nothing. The pictures come after everything that can be refused: whatever
/// is on the disk by then stays there when the rest fails.
async fn change(app: App, seen: Account, wanted: Wanted) -> Result<(), ApiError> {
    let app = &app;
    let mut work = app.database.begin().await?;
    let account = present(&mut work, (&seen, &wanted)).await?;
    let Wanted {
        wishes,
        avatar,
        background,
        moving,
    } = wanted;
    rename(app, &mut work, (&account, wishes.username.as_deref())).await?;
    let letter = move_address(app, &mut work, (&account, &wishes, moving)).await?;
    work.save_preferences(account.id, &wishes.preferences)
        .await?;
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
    match letter {
        Some((to, purpose, code)) => mail_code(app, work, to, (purpose, code)).await?,
        None => work.commit().await?,
    }
    app.drop_pictures(taken_down.into_iter().flatten()).await;
    if wishes.is_shown_elsewhere {
        app.events.publish(account.id, "settings_changed");
    }
    Ok(())
}

/// The account as it is by now. Another address needs it held, with the password it had. So does
/// another picture: of two changes at once, the second has to take down what the first hung up. The
/// rest is written over whatever is there.
async fn present(
    work: &mut Work,
    (seen, wanted): (&Account, &Wanted),
) -> Result<Account, ApiError> {
    let mut pictures = [&wanted.avatar, &wanted.background].into_iter();
    let has_picture = pictures.any(|change| !matches!(change, Change::None));
    if wanted.wishes.email.is_some() || has_picture {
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

/// Begins a move to another address, or calls one off when the present address is all that was
/// sent: the app's "Save changes" sends every field, the untouched address too. Gives the code to be
/// mailed, where and what for. A confirmed address stays until the new one proves itself. One that
/// nobody confirmed is replaced at once: it may be the mistake, and there is nothing to go back to.
async fn move_address(
    app: &App,
    work: &mut Work,
    (account, wishes, moving): (&Account, &Wishes, Option<Moving>),
) -> Result<Option<(Recipient, Purpose, Code)>, ApiError> {
    let Some(email) = new_address(account, wishes) else {
        if wishes.is_only_email {
            cancel_change(work, account.id).await?;
        }
        return Ok(None);
    };
    // The account may have got another address since its owner sent what was the present one.
    let Moving { proven, code } = moving.ok_or(PASSWORD_NEEDED)?;
    proven.still_holds(account)?;
    claim_send_slot(app, account.id)?;
    require_free(work, account, &email).await?;
    cancel_change(work, account.id).await?;
    let purpose = if account.email_confirmed {
        work.set_pending_email(account.id, Some(&email)).await?;
        Purpose::Change
    } else {
        mend(work, account.id, &email).await?;
        Purpose::Register
    };
    let to = Recipient::unproven(account.id, email);
    check_day(app, work, (&to, purpose)).await?;
    Ok(Some((to, purpose, Code::or_new(code, app).await?)))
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

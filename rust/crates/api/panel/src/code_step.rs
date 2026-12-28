/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:54.813365
+ Revised: 	2026/12/28 06:30:04.763743
*/

//! The panel's sign-in, second step: a code of the account's authenticator, or a recovery code.
//!
//! Only the session of the first step opens it. A right code makes it a full one; a wrong one is
//! an offence of the address, like a wrong password.

use axum::http::{Method, StatusCode};
use axum::response::Response;
use renar_api_account::{Checked, Kinds, reserve_guess, slow_down, try_code};
use renar_api_shared::{ApiError, Route, Text, see_other};
use renar_model_auth::PanelStage;
use renar_model_guard::Subject;
use renar_platform_database::panel::Holder;

use crate::html::{show, show_ok};
use crate::next::safe_next;
use crate::pages::CodePage;
use crate::route::{Visit, open, open_form};
use crate::session::{Admin, Opening, any_session, opened, require_configured};
use crate::stop::{Shown, Stop};

/// What a wrong code is answered with, wherever the panel asks for one.
pub const WRONG: &str = "Wrong code.";
/// The same for one too many.
pub const TOO_MANY: &str =
    "Too many wrong codes for this account. Wait a few minutes and try again.";
/// The same for a right one that was used before.
pub const JUST_USED: &str =
    "That code was just used. Wait for the next one in your authenticator app.";

pub fn routes() -> [Route; 2] {
    [
        open(Method::GET, "/admin/login/code", ask),
        open_form("/admin/login/code", submit),
    ]
}

/// Whose session waits for this step; anyone else goes back to the sign-in.
pub async fn waiting(visit: &Visit, stage: PanelStage) -> Result<Admin, Stop> {
    let mut work = visit.app.database.begin().await?;
    require_configured(&mut work).await?;
    let admin = any_session(&visit.app, &mut work, &visit.asked).await?;
    admin
        .filter(|admin| admin.stage == stage)
        .ok_or_else(|| visit.go_to("/login").into())
}

async fn ask(visit: Visit) -> Shown {
    let next = visit.call.query().optional("next", &Text::any());
    let admin = waiting(&visit, PanelStage::Code).await?;
    let root = visit.root();
    show_ok(&CodePage {
        root,
        next: safe_next(next.as_deref().unwrap_or_default(), root),
        username: &admin.username,
        problem: "",
    })
}

async fn submit(mut visit: Visit) -> Shown {
    let admin = waiting(&visit, PanelStage::Code).await?;
    let mut field = |name| visit.form.or(name, &Text::any(), String::new());
    let (code, next) = (field("code"), field("next"));
    let (id, ip, root) = (admin.user_id, visit.ip(), visit.root());
    let next = safe_next(&next, root);
    let again = |status, problem| {
        let page = CodePage {
            root,
            next,
            username: &admin.username,
            problem,
        };
        show(status, &page)
    };
    let subject = Subject::AuthenticatorCode(id);
    let Ok(guess) = reserve_guess(&visit.app, &subject, &ip) else {
        tracing::warn!("the code step of admin {id} waits for {ip}");
        return again(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    };
    let checked = try_code(&visit.app, id, (&code, Kinds::WithRecovery)).await?;
    if let Checked::Accepted { recovery_left } = checked {
        visit.app.budgets.clear(&subject, &ip);
        return Ok(signed_in(&visit, &admin, (recovery_left, next)).await?);
    }
    tracing::warn!("a code of admin {id} from {ip} is refused: {checked:?}");
    // It proves the secret, so it is no offence, but it doesn't pass twice.
    if checked == Checked::Reused {
        if let Some(guess) = guess {
            visit.app.budgets.refund(&guess);
        }
        return again(StatusCode::UNAUTHORIZED, JUST_USED);
    }
    slow_down(&visit.app, &subject).await;
    visit.app.note_panel_offence(&ip).await;
    again(StatusCode::UNAUTHORIZED, WRONG)
}

/// The page asked for, or, after a recovery code, the one that says how many are left.
async fn signed_in(
    visit: &Visit,
    admin: &Admin,
    (recovery_left, next): (Option<i64>, &str),
) -> Result<Response, ApiError> {
    let (id, ip) = (admin.user_id, visit.ip());
    let response = if let Some(left) = recovery_left {
        tracing::warn!("admin {id} signed in with a recovery code from {ip}; {left} left");
        visit.go_to("/security?used=1")
    } else {
        tracing::info!("admin {id} signed in from {ip}");
        see_other(next)
    };
    strengthened(visit, (admin, admin.version), response).await
}

/// Gives the browser the full session of an account that proved its authenticator, which was of the
/// version `proven` then.
pub async fn strengthened(
    visit: &Visit,
    (admin, proven): (&Admin, i32),
    response: Response,
) -> Result<Response, ApiError> {
    let mut work = visit.app.database.begin().await?;
    // The role may be gone since the step began, the password that opened it changed, or the
    // authenticator that was proven replaced or turned off.
    let holder = work.holder(admin.user_id).await?;
    let same = |holder: &Holder| {
        holder.password_hash == admin.seen().password_hash && holder.version == proven
    };
    let Some(holder) = holder.filter(same) else {
        let id = admin.user_id;
        tracing::info!("the sign-in of admin {id} ends: its role, password or codes just changed");
        return Ok(visit.go_to("/login"));
    };
    let session = (&holder, Opening::at(PanelStage::Full));
    Ok(opened(&visit.app, (&visit.asked, response), session))
}

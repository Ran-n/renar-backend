/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:59.220235
+ Revised: 	2026/12/25 20:57:15.431761
*/

//! The panel's sign-in, first step: name and password.
//!
//! A right pair opens a short session that is only good for the next step: the code, or setting an
//! authenticator up when the account has none yet, because every admin signs in with one. A wrong
//! pair is one offence of the address, whatever was wrong with it.

use axum::http::{Method, StatusCode};
use renar_api_account::{password_opens, reserve_guess, slow_down};
use renar_api_shared::{ApiError, Route, Text};
use renar_model_auth::{PanelStage, username_key};
use renar_model_guard::{Subject, is_nobodys};
use renar_platform_database::panel::Holder;

use crate::html::{show, show_ok};
use crate::next::safe_next;
use crate::pages::PasswordPage;
use crate::route::{Visit, in_query, open, open_form};
use crate::session::{Opening, any_session, opened, require_configured};
use crate::stop::Shown;

const WRONG: &str = "Wrong username or password.";
const TOO_MANY: &str =
    "Too many wrong passwords for this account. Wait a few minutes and try again.";

pub fn routes() -> [Route; 3] {
    [
        open(Method::GET, "/admin/login", ask),
        open_form("/admin/login", submit),
        open(Method::POST, "/admin/logout", log_out),
    ]
}

/// Where a session that got this far goes, below the panel's root: its own step, or the page that
/// was asked for.
fn after(stage: PanelStage, (target, root): (&str, &str)) -> String {
    match stage {
        PanelStage::Code => format!("{root}/login/code?next={}", in_query(target)),
        PanelStage::Enrol => format!("{root}/enrol"),
        PanelStage::Full => target.to_owned(),
    }
}

async fn ask(visit: Visit) -> Shown {
    let next = visit.call.query().optional("next", &Text::any());
    let root = visit.root();
    let next = safe_next(next.as_deref().unwrap_or_default(), root);
    let mut work = visit.app.database.begin().await?;
    require_configured(&mut work).await?;
    if let Some(admin) = any_session(&visit.app, &mut work, &visit.asked).await? {
        let target = after(admin.stage, (next, root));
        return Ok(renar_api_shared::see_other(&target));
    }
    show_ok(&PasswordPage {
        root,
        next,
        username: "",
        problem: "",
    })
}

async fn submit(mut visit: Visit) -> Shown {
    require_configured(&mut visit.app.database.begin().await?).await?;
    let mut field = |name| visit.form.or(name, &Text::any(), String::new());
    let (username, password, next) = (field("username"), field("password"), field("next"));
    let (ip, root) = (visit.ip(), visit.root());
    let next = safe_next(&next, root);
    let again = |status, problem| {
        let username = &username;
        let page = PasswordPage {
            root,
            next,
            username,
            problem,
        };
        show(status, &page)
    };
    let subject = Subject::panel(&username);
    if reserve_guess(&visit.app, &subject, &ip).is_err() {
        tracing::warn!("the panel's password step waits for {ip}");
        return again(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    let Some(holder) = opened_by(&visit, &username, password).await? else {
        // Not the name that was typed: now and then a password lands in that field.
        tracing::warn!("a sign-in to the panel failed from {ip}");
        slow_down(&visit.app, &subject).await;
        visit.app.note_panel_offence(&ip).await;
        return again(StatusCode::UNAUTHORIZED, WRONG);
    };
    visit.app.budgets.clear(&subject, &ip);
    let stage = if holder.has_authenticator {
        PanelStage::Code
    } else {
        PanelStage::Enrol
    };
    let name = &holder.username;
    tracing::info!("admin {name} passed the password step from {ip}, next: {stage:?}");
    let response = renar_api_shared::see_other(&after(stage, (next, root)));
    let session = (&holder, Opening::at(stage));
    Ok(opened(&visit.app, (&visit.asked, response), session))
}

/// Whom these credentials sign in. A hash is checked whether or not the name has a role, so the
/// time it takes tells neither who has one nor which accounts exist.
async fn opened_by(
    visit: &Visit,
    username: &str,
    password: String,
) -> Result<Option<Holder>, ApiError> {
    let holder = if is_nobodys(username) {
        None
    } else {
        // The check of the password takes long: the connection goes back first.
        let mut work = visit.app.database.begin().await?;
        work.holder_by_key(&username_key(username)).await?
    };
    let hash = holder.as_ref().map(|holder| holder.password_hash.clone());
    let is_right = password_opens(&visit.app, hash, password).await?;
    Ok(holder.filter(|holder| is_right && holder.may_sign_in))
}

async fn log_out(visit: Visit) -> Shown {
    let response = visit.go_to("/login");
    Ok(visit.app.without_panel_cookie(response, &visit.asked))
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.236807
+ Revised: 	2026/12/28 06:30:04.836208
*/

//! "Set up your authenticator": the one page an account with a role and without an authenticator
//! can open.
//!
//! The same secret is shown until a code from it turns it on, for the app's sign-in too. Then the
//! session is a full one, and the account's recovery codes are shown, this once.

use axum::http::{Method, StatusCode};
use axum::response::Response;
use renar_api_account::{
    Enrolled, Enrolling, begin_enrolment, finish_enrolment, pending_secret, reserve_guess,
};
use renar_api_shared::{Route, Text, not_kept};
use renar_model_auth::{PanelStage, secret_link};
use renar_model_guard::Subject;

use crate::code_step::{TOO_MANY, WRONG, strengthened, waiting};
use crate::html::show;
use crate::pages::EnrolPage;
use crate::qr;
use crate::route::{Visit, open, open_form};
use crate::security::codes_page;
use crate::session::Admin;
use crate::stop::Shown;

pub fn routes() -> [Route; 2] {
    [
        open(Method::GET, "/admin/enrol", ask),
        open_form("/admin/enrol", submit),
    ]
}

async fn pending(visit: &Visit, admin: &Admin) -> Result<Option<String>, crate::stop::Stop> {
    let mut work = visit.app.database.begin().await?;
    Ok(pending_secret(&visit.app, &mut work, admin.user_id).await?)
}

async fn ask(visit: Visit) -> Shown {
    let admin = waiting(&visit, PanelStage::Enrol).await?;
    let secret = match pending(&visit, &admin).await? {
        Some(secret) => secret,
        None => begin_enrolment(&visit.app, admin.user_id).await?,
    };
    let shown = shown((&visit, &admin), &secret, (StatusCode::OK, ""));
    shown.map(not_kept)
}

fn shown(
    (visit, admin): (&Visit, &Admin),
    secret: &str,
    (status, problem): (StatusCode, &str),
) -> Shown {
    let username = &admin.username;
    let page = EnrolPage {
        root: visit.root(),
        username,
        secret,
        qr: &qr::picture(&secret_link(secret, username))?,
        problem,
    };
    show(status, &page)
}

/// The page again, with the same secret; without one the sign-in starts over.
async fn again(who: (&Visit, &Admin), problem: (StatusCode, &str)) -> Shown {
    match pending(who.0, who.1).await? {
        Some(secret) => shown(who, &secret, problem),
        None => Ok(who.0.go_to("/login")),
    }
}

async fn submit(mut visit: Visit) -> Shown {
    let admin = waiting(&visit, PanelStage::Enrol).await?;
    let code = visit.form.or("code", &Text::any(), String::new());
    let (id, ip) = (admin.user_id, visit.ip());
    let who = (&visit, &admin);
    let Ok(guess) = reserve_guess(&visit.app, &Subject::AuthenticatorCode(id), &ip) else {
        tracing::warn!("the authenticator set-up of account {id} waits for {ip}");
        return again(who, (StatusCode::TOO_MANY_REQUESTS, TOO_MANY)).await;
    };
    let enrolling = Enrolling {
        seen: admin.seen(),
        code: &code,
        token: None,
    };
    match finish_enrolment(&visit.app, enrolling, guess).await? {
        Enrolled::Restart | Enrolled::PasswordChanged => Ok(visit.go_to("/login")),
        Enrolled::Wrong => {
            tracing::warn!("a wrong code sets no authenticator up for account {id} from {ip}");
            visit.app.note_panel_offence(&ip).await;
            again(who, (StatusCode::UNAUTHORIZED, WRONG)).await
        }
        Enrolled::Done(codes) => {
            let page: Response = codes_page(&visit, &admin, &codes)?;
            // Turning it on made it the next version.
            let proven = admin.version + 1;
            Ok(strengthened(&visit, (&admin, proven), page).await?)
        }
    }
}

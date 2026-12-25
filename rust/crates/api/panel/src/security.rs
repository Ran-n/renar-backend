/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:58.831434
+ Revised: 	2026/12/25 17:57:58.831434
*/

//! The signed-in admin's own Security page: how many recovery codes are left, and new ones.

use askama::Template;
use axum::http::StatusCode;
use axum::response::Response;
use renar_api_account::replace_recovery_codes;
use renar_api_shared::{Route, Text, Whole, not_kept};

use crate::confirm::{Refusal, refusal};
use crate::html::{Frame, show, show_ok};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};

const ICON: &str = "&#x1F511;";
/// How many recovery codes an account has when they are new.
const TOTAL: i64 = 10;
/// So few that new ones should be made.
const FEW: i64 = 3;

#[derive(Template)]
#[template(path = "own/codes.html")]
struct CodesPage<'a> {
    frame: Frame<'a>,
    codes: &'a [String],
    can_save: bool,
}

#[derive(Template)]
#[template(path = "own/security.html")]
struct SecurityPage<'a> {
    frame: Frame<'a>,
    username: &'a str,
    left: i64,
    total: i64,
    percent: i64,
    is_low: bool,
    count: &'a str,
    note: &'a str,
    problem: &'a str,
}

pub fn routes() -> [Route; 2] {
    [
        page("/admin/security", read),
        form("/admin/security/recovery-codes", renew),
    ]
}

/// New recovery codes, which no one may keep a copy of. The admin app can neither save a file that
/// a page makes nor print, so a phone gets no buttons for it.
pub fn codes_page(visit: &Visit, admin: &Admin, codes: &[String]) -> Result<Response, Stop> {
    let frame = Frame {
        root: visit.root(),
        title: "Recovery codes",
        icon: ICON,
    };
    let can_save = admin.is_strong();
    show_ok(&CodesPage {
        frame,
        codes,
        can_save,
    })
    .map(not_kept)
}

async fn left(visit: &Visit, admin: &Admin) -> Result<i64, Stop> {
    let mut work = visit.app.database.begin().await?;
    Ok(work.recovery_codes_left(admin.user_id).await?)
}

async fn shown((visit, admin): (&Visit, &Admin), note: &str, problem: Refusal) -> Shown {
    let left = left(visit, admin).await?;
    let page = SecurityPage {
        frame: Frame {
            root: visit.root(),
            title: "Security",
            icon: ICON,
        },
        username: &admin.username,
        left,
        total: TOTAL,
        percent: 100 * left / TOTAL,
        is_low: left <= FEW,
        count: &format!("{left} of {TOTAL}"),
        note: match note {
            "" if left <= FEW => "You are running low: make new codes now.",
            note => note,
        },
        problem: problem.1,
    };
    show(problem.0, &page)
}

async fn read(visit: Visit, admin: Admin) -> Shown {
    let mut query = visit.call.query();
    let used = query.or("used", &Whole::any(), 0) != 0;
    query.finish()?;
    let note = if used {
        let left = left(&visit, &admin).await?;
        format!("You signed in with a recovery code. {left} left.")
    } else {
        String::new()
    };
    shown((&visit, &admin), &note, (StatusCode::OK, "")).await
}

async fn renew(mut visit: Visit, admin: Admin) -> Shown {
    let code = visit.form.or("code", &Text::any(), String::new());
    if let Some(refused) = refusal(&visit, &admin, &code).await? {
        return shown((&visit, &admin), "", refused).await;
    }
    let mut work = visit.app.database.begin().await?;
    let codes = replace_recovery_codes(&mut work, admin.user_id).await?;
    work.commit().await?;
    tracing::warn!("admin {} made new recovery codes", admin.username);
    codes_page(&visit, &admin, &codes)
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:57.660951
+ Revised: 	2026/12/26 01:26:05.480519
*/

//! The Phones page: pairing a phone with the signed-in account, and cutting one off.
//!
//! Pairing asks for an authenticator code, also from a phone's own session, and shows a QR code
//! with the panel's address, a pairing code that is good once and, where Cloudflare Access guards
//! the panel, the token that opens its door for the phone. That one opens nothing else.

use std::time::{Duration, Instant};

use askama::Template;
use axum::http::StatusCode;
use renar_api_shared::{Route, Text, Whole, not_kept};
use renar_platform_database::panel::Phone;
use serde_json::json;

use crate::confirm::{Refusal, refusal};
use crate::html::{Frame, show, show_ok};
use crate::one_use::{OneUse, Terms, random_token};
use crate::qr;
use crate::route::{Visit, button, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};

const ICON: &str = "&#x1F4F1;";
const BUSY: &str = "Too many pairings are waiting; try again in 5 minutes.";
/// The most phones one account has.
pub const MOST: usize = 5;
const PAIRING: Terms = Terms {
    lasts: Duration::from_mins(5),
    each: usize::MAX,
};

/// The pairing codes that were shown and not used yet, each with its account and the
/// fingerprint of the session that asked for it. A code ends with what that stands for: a
/// command that changes a password is another program, and can't reach the codes themselves.
#[derive(Default)]
pub struct Pairings(pub OneUse<(i32, String)>);

#[derive(Template)]
#[template(path = "own/devices.html")]
struct PhonesPage<'a> {
    frame: Frame<'a>,
    phones: &'a [Phone],
    count: &'a str,
    most: usize,
    is_full: bool,
    problem: &'a str,
}

#[derive(Template)]
#[template(path = "own/pairing.html")]
struct PairingPage<'a> {
    frame: Frame<'a>,
    qr: &'a str,
}

pub fn routes() -> [Route; 4] {
    [
        page("/admin/devices", read),
        form("/admin/devices/pair-code", begin),
        form("/admin/devices/{device_id}/acknowledge", acknowledge),
        button("/admin/devices/{device_id}/remove", remove),
    ]
}

async fn shown((visit, admin): (&Visit, &Admin), problem: Refusal) -> Shown {
    let mut work = visit.app.database.begin().await?;
    let phones = work.phones_of(admin.user_id).await?;
    let page = PhonesPage {
        frame: Frame {
            root: visit.root(),
            title: "Phones",
            icon: ICON,
        },
        phones: &phones,
        count: &format!("{} of {MOST}", phones.len()),
        most: MOST,
        is_full: phones.len() >= MOST,
        problem: problem.1,
    };
    show(problem.0, &page)
}

async fn read(visit: Visit, admin: Admin) -> Shown {
    shown((&visit, &admin), (StatusCode::OK, "")).await
}

/// What the QR code tells the phone.
fn payload(visit: &Visit, code: &str) -> String {
    let settings = &visit.app.settings.admin;
    let scheme = visit.app.request_scheme(&visit.asked);
    let host = visit.asked.header("host").unwrap_or_default();
    let server = format!("{scheme}://{host}{}", visit.root());
    let mut payload = json!({ "v": 1, "server": server, "code": code });
    if !settings.access_phone_client_id.is_empty() {
        payload["cf_client_id"] = settings.access_phone_client_id.expose().into();
        payload["cf_client_secret"] = settings.access_phone_client_secret.expose().into();
    }
    payload.to_string()
}

async fn begin(mut visit: Visit, admin: Admin) -> Shown {
    let code = visit.form.or("code", &Text::any(), String::new());
    let who = (&visit, &admin);
    if let Some(refused) = refusal(&visit, &admin, &code).await? {
        return shown(who, refused).await;
    }
    let code = random_token::<16>();
    let pairings = visit.app.memory::<Pairings>();
    let owner = (admin.user_id, admin.fingerprint.clone());
    if !pairings.0.hold((&code, owner), PAIRING, Instant::now()) {
        let name = &admin.username;
        tracing::warn!("admin {name} gets no pairing code: too many are waiting");
        return shown(who, (StatusCode::SERVICE_UNAVAILABLE, BUSY)).await;
    }
    let page = PairingPage {
        frame: Frame {
            root: visit.root(),
            title: "Pair a phone",
            icon: ICON,
        },
        qr: &qr::picture(&payload(&visit, &code))?,
    };
    show_ok(&page).map(not_kept)
}

fn phone_id(visit: &Visit) -> Result<i64, Stop> {
    let mut path = visit.call.path();
    let id = path.required("device_id", &Whole::any());
    path.finish()?;
    Ok(id)
}

/// "It was me", on the first page's word of a new phone. A phone's own session types a code for
/// it: a phone that someone else paired must not hide its own notice.
async fn acknowledge(mut visit: Visit, admin: Admin) -> Shown {
    let id = phone_id(&visit)?;
    let code = visit.form.or("code", &Text::any(), String::new());
    if !admin.is_strong()
        && let Some(refused) = refusal(&visit, &admin, &code).await?
    {
        return shown((&visit, &admin), refused).await;
    }
    let mut work = visit.app.database.begin().await?;
    if work.acknowledge_phone(admin.user_id, id).await? {
        work.commit().await?;
        tracing::info!("admin {} confirmed phone {id}", admin.username);
    }
    Ok(visit.go_to("/"))
}

async fn remove(visit: Visit, admin: Admin) -> Shown {
    let id = phone_id(&visit)?;
    let mut work = visit.app.database.begin().await?;
    if work.remove_phone(admin.user_id, id).await? {
        work.commit().await?;
        tracing::warn!("admin {} removed phone {id}", admin.username);
    }
    Ok(visit.go_to("/devices"))
}

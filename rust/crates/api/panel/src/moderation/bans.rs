/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:10.264596
+ Revised: 	2026/12/28 04:43:51.327450
*/

//! `GET /admin/bans`: the addresses banned for good, and lifting a ban.

use askama::Template;
use renar_api_shared::Route;
use renar_platform_database::panel::BannedAddress;

use crate::html::{Frame, show_ok};
use crate::route::{Visit, button, page};
use crate::session::Admin;
use crate::stop::Shown;
use crate::target::{not_there, number};

/// The database lists so many, the newest, and leaves out the rest.
const LISTED: usize = 500;

#[derive(Template)]
#[template(path = "moderation/bans.html")]
struct BansPage<'a> {
    frame: Frame<'a>,
    bans: Vec<BannedAddress>,
    are_all: bool,
}

pub fn routes() -> [Route; 2] {
    [
        page("/admin/bans", read),
        button("/admin/bans/{ban_id}/delete", lift),
    ]
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let mut work = visit.app.database.begin().await?;
    let bans = work.banned_addresses().await?;
    show_ok(&BansPage {
        frame: Frame {
            root: visit.root(),
            title: "Banned IPs",
            icon: include_str!("../../templates/icons/shield_off.svg"),
        },
        are_all: bans.len() < LISTED,
        bans,
    })
}

/// `POST /admin/bans/{ban_id}/delete`. A ban for a while, which only this server's memory has,
/// stays until it ends.
async fn lift(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "ban_id")?;
    let mut work = visit.app.database.begin().await?;
    let ban = work.banned_address(id).await?;
    let ban = ban.ok_or_else(|| not_there("Ban not found"))?;
    visit.app.pardon(&ban.ip);
    work.unban_address(&ban.ip).await?;
    work.commit().await?;
    let (who, ip, reason) = (admin.user_id, &ban.ip, &ban.reason);
    tracing::info!("admin={who} unbanned ip={ip} (was: {reason})");
    Ok(visit.go_to("/bans"))
}

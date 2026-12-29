/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:55.131447
+ Revised: 	2026/12/29 17:07:22.870029
*/

//! The first page of the panel: a tile for each part of it, and the phones to be confirmed.

use askama::Template;
use axum::http::Method;
use chrono::{TimeDelta, Utc};
use renar_api_shared::Route;
use renar_platform_database::panel::{PanelRole, Phone};

use crate::html::show_ok;
use crate::roles::may_open;
use crate::route::{Visit, page};
use crate::session::Admin;
use crate::stop::Shown;

/// How long a new phone is named here until its owner says that it is theirs.
const NEW_FOR: TimeDelta = TimeDelta::days(7);

struct Tile {
    /// Its page, below the root of the panel.
    page: &'static str,
    name: &'static str,
    about: &'static str,
    icon: &'static str,
}

const TILES: [Tile; 17] = [
    Tile {
        page: "/users",
        name: "User Manager",
        about: "Inspect and delete user accounts",
        icon: include_str!("../templates/icons/users.svg"),
    },
    Tile {
        page: "/usage",
        name: "Usage & Analytics",
        about: "Requests by endpoint and site-wide activity",
        icon: include_str!("../templates/icons/usage.svg"),
    },
    Tile {
        page: "/comments",
        name: "Comment Manager",
        about: "Read and delete user comments",
        icon: include_str!("../templates/icons/comments.svg"),
    },
    Tile {
        page: "/reported-reviews",
        name: "Reported Reviews",
        about: "Reviews flagged by users; delete the bad ones",
        icon: include_str!("../templates/icons/reported_reviews.svg"),
    },
    Tile {
        page: "/decisions",
        name: "Moderation Decisions",
        about: "Every removal and restriction, its reason and whether the user was e-mailed",
        icon: include_str!("../templates/icons/decisions.svg"),
    },
    Tile {
        page: "/reported-users",
        name: "Reported Users",
        about: "Profiles flagged by users, with the reasons given",
        icon: include_str!("../templates/icons/reported_users.svg"),
    },
    Tile {
        page: "/bans",
        name: "Banned IPs",
        about: "Review and lift permanent honeypot bans",
        icon: include_str!("../templates/icons/bans.svg"),
    },
    Tile {
        page: "/settings",
        name: "Site Settings",
        about: "Registration mode and anti-abuse tuning",
        icon: include_str!("../templates/icons/settings.svg"),
    },
    Tile {
        page: "/invites",
        name: "Invite Codes",
        about: "Generate and manage registration invites",
        icon: include_str!("../templates/icons/invites.svg"),
    },
    Tile {
        page: "/leaks",
        name: "Leaks",
        about: "Episodes that got out before their air date",
        icon: include_str!("../templates/icons/leaks.svg"),
    },
    Tile {
        page: "/periodic-tasks",
        name: "Periodic Tasks",
        about: "Enable, schedule, and monitor background pollers",
        icon: include_str!("../templates/icons/periodic_tasks.svg"),
    },
    Tile {
        page: "/premium",
        name: "Premium Features",
        about: "Toggle each premium perk on or off site-wide",
        icon: include_str!("../templates/icons/premium.svg"),
    },
    Tile {
        page: "/app-releases",
        name: "App Releases",
        about: "Android builds served to in-app updates",
        icon: include_str!("../templates/icons/app_releases.svg"),
    },
    Tile {
        page: "/update",
        name: "Server Update",
        about: "Pull the latest version and restart",
        icon: include_str!("../templates/icons/server_update.svg"),
    },
    Tile {
        page: "/security",
        name: "Security",
        about: "Your recovery codes",
        icon: include_str!("../templates/icons/security.svg"),
    },
    Tile {
        page: "/legal-notices",
        name: "Legal notices",
        about: "Tell users the legal texts changed",
        icon: include_str!("../templates/icons/legal_notices.svg"),
    },
    Tile {
        page: "/devices",
        name: "Phones",
        about: "Phones paired with your account",
        icon: include_str!("../templates/icons/devices.svg"),
    },
];

#[derive(Template)]
#[template(path = "dashboard.html")]
struct Dashboard<'a> {
    root: &'a str,
    role: &'a str,
    new_phones: Vec<Phone>,
    asks_code: bool,
    tiles: Vec<&'a Tile>,
}

pub fn routes() -> [Route; 2] {
    [page("/admin", read), page("/admin/", read)]
}

async fn read(visit: Visit, admin: Admin) -> Shown {
    let mut work = visit.app.database.begin().await?;
    let phones = work.phones_of(admin.user_id).await?;
    let since = Utc::now() - NEW_FOR;
    let is_new = |phone: &Phone| phone.created_at >= since && phone.acknowledged_at.is_none();
    let is_open = |tile: &&Tile| may_open(admin.role, &Method::GET, tile.page);
    show_ok(&Dashboard {
        root: visit.root(),
        role: match admin.role {
            PanelRole::Admin => "Admin",
            PanelRole::Moderator => "Moderator",
        },
        new_phones: phones.into_iter().filter(is_new).collect(),
        // A phone that someone else paired must not hide its own notice.
        asks_code: !admin.is_strong(),
        tiles: TILES.iter().filter(is_open).collect(),
    })
}

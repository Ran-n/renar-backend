/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:14.181741
+ Revised: 	2026/12/25 18:17:14.181741
*/

//! `GET /admin/users`: every account, a page of them at a time.

use askama::Template;
use chrono::{DateTime, Utc};
use renar_api_shared::Whole;
use renar_platform_database::panel::{ListedUser, SiteTotals};

use super::badges::Badges;
use crate::html::{Frame, show_ok};
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::Shown;

const PAGE: i64 = 200;

struct Row {
    user: ListedUser,
    badges: Badges,
}

impl Row {
    /// The three moments of the row, as the page sorts and shows them.
    fn moments(&self) -> [Option<DateTime<Utc>>; 3] {
        let user = &self.user;
        [Some(user.created_at), user.last_login, user.last_active_at]
    }
}

#[derive(Template)]
#[template(path = "users/list.html")]
struct ListPage<'a> {
    frame: Frame<'a>,
    rows: Vec<Row>,
    totals: SiteTotals,
    page: i64,
    pages: i64,
}

/// A moment as the table sorts it.
fn sortable(at: Option<&DateTime<Utc>>) -> String {
    at.map_or_else(String::new, |at| {
        at.format("%Y-%m-%dT%H:%M:%S%.6f+00:00").to_string()
    })
}

pub async fn read(visit: Visit, _admin: Admin) -> Shown {
    let mut query = visit.call.query();
    let page = query.or("page", &Whole::from(1), 1);
    query.finish()?;
    let mut work = visit.app.database.begin().await?;
    let totals = work.site_totals().await?;
    let from = page.saturating_sub(1).saturating_mul(PAGE);
    let mut users = work.list_users((PAGE, from)).await?;
    // The database orders by name with its own idea of letters; the page puts small ones and
    // capitals together.
    users.sort_by_cached_key(|user| user.username.to_lowercase());
    let now = Utc::now();
    let row = |user| Row {
        badges: Badges::of_listed(&user, now),
        user,
    };
    show_ok(&ListPage {
        frame: Frame {
            root: visit.root(),
            title: "User Manager",
            icon: "&#x1F465;",
        },
        rows: users.into_iter().map(row).collect(),
        pages: ((totals.users + PAGE - 1) / PAGE).max(1),
        totals,
        page,
    })
}

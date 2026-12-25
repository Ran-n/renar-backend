/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:13.860909
+ Revised: 	2026/12/25 18:17:13.860909
*/

//! `GET /admin/users/{user_id}`: what an account is and did, and the forms that act on it.

use askama::Template;
use axum::http::Method;
use chrono::{DateTime, Utc};
use renar_platform_database::panel::{Activity, Moments, PanelRole};
use renar_platform_database::{Account, Work};

use super::badges::Badges;
use super::premium::is_forever;
use crate::charts::{Breakdown, Counted, Daily, since};
use crate::html::{Back, Frame, show_ok, spaced, stamp};
use crate::roles::may_open;
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, number, person};

/// Which of the page's forms its reader may send. The others aren't shown.
struct Allowed {
    role: PanelRole,
    /// A moderator does nothing to an account with a role.
    is_locked: bool,
}

impl Allowed {
    /// Whether they may send the form to this place below the account's page.
    fn to(&self, action: &str) -> bool {
        let route = format!("/users/{{user_id}}{action}");
        !self.is_locked && may_open(self.role, &Method::POST, &route)
    }
}

#[derive(Template)]
#[template(path = "users/detail.html")]
struct DetailPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    user: &'a Account,
    badges: Badges,
    role: Option<&'static str>,
    allowed: Allowed,
    /// Whether the bar has its button to sign out, which the Python server takes away from
    /// moderators here together with the forms they may not send.
    can_log_out: bool,
    premium: String,
    activity: Activity,
    daily: Vec<Daily>,
    rows: Vec<Breakdown>,
}

impl DetailPage<'_> {
    /// Where a form is sent, below the account's page.
    fn at(&self, action: &str) -> String {
        format!("{}/users/{}{action}", self.frame.root, self.user.id)
    }
}

fn premium_state(user: &Account, now: DateTime<Utc>) -> String {
    match user.premium_until {
        Some(until) if is_forever(until) => "Premium active forever".to_owned(),
        Some(until) if until > now => format!("Premium active until {}", stamp(&until)),
        Some(until) => format!("Premium lapsed {}", stamp(&until)),
        None => "No premium".to_owned(),
    }
}

async fn daily(work: &mut Work, id: i32, more: String) -> Result<Vec<Daily>, Stop> {
    let now = Utc::now();
    let mut charts = Vec::new();
    for (moments, title, unit) in [
        (Moments::Requests, "Requests per day", "requests"),
        (Moments::Logins, "Connections per day", "logins"),
        (Moments::Watches, "Watches per day", "watches"),
        (Moments::Comments, "Comments per day", "comments"),
        (Moments::Added, "Library adds per day", "added"),
    ] {
        let counts = work.per_day(id, (moments, since(now))).await?;
        charts.push(Daily::new((title, unit), &counts, now));
    }
    if let Some(requests) = charts.first_mut() {
        requests.more = Some((more, "View endpoint breakdown"));
    }
    Ok(charts)
}

/// Each count with the titles it is of.
fn linked(counts: Vec<(String, i64)>, link: &str) -> Vec<Counted> {
    let linked = |(name, count): (String, i64)| {
        let label = spaced(&name);
        (label, count, Some(format!("{link}{name}")))
    };
    counts.into_iter().map(linked).collect()
}

async fn rows(work: &mut Work, id: i32, page: &str) -> Result<Vec<Breakdown>, Stop> {
    let types = work.library_by_type(id).await?;
    let types = linked(types, &format!("{page}/library?media_type="));
    let statuses = work.library_by_status(id).await?;
    let statuses = linked(statuses, &format!("{page}/library?status="));
    Ok(vec![
        Breakdown::new(("Library by type", "items"), types),
        Breakdown::new(("Library by status", "items"), statuses),
    ])
}

pub async fn read(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let id = person(&mut work, id).await?.id;
    let user = work.account(id).await?;
    let user = user.ok_or_else(|| not_there("User not found"))?;
    let role = work.roles_of(&[user.id]).await?;
    let role = role.first().map(|(_, role)| *role);
    let page = format!("{}/users/{}", visit.root(), user.id);
    let is_admin = admin.role == PanelRole::Admin;
    show_ok(&DetailPage {
        frame: Frame {
            root: visit.root(),
            title: &user.username,
            icon: "&#x1F464;",
        },
        back: Back {
            name: "User Detail",
            link: format!("{}/users", visit.root()),
            pill: "Users",
            label: "Back to users",
        },
        badges: Badges::of(&user, Utc::now()),
        role: role.map(PanelRole::name),
        allowed: Allowed {
            role: admin.role,
            is_locked: !is_admin && role.is_some(),
        },
        can_log_out: is_admin,
        premium: premium_state(&user, Utc::now()),
        activity: work.activity(user.id).await?,
        daily: daily(&mut work, user.id, format!("{page}/endpoints")).await?,
        rows: rows(&mut work, user.id, &page).await?,
        user: &user,
    })
}

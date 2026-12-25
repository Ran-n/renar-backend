/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:44:02.095581
+ Revised: 	2026/12/25 18:44:02.095581
*/

//! `/admin/usage`: how the whole site is used, and who calls a route.

use askama::Template;
use chrono::Utc;
use renar_api_shared::{Route, Text};
use renar_platform_database::panel::{Caller, SiteUsage};

use crate::charts::{Breakdown, Counted, Daily, Endpoints, since};
use crate::html::{Back, Frame, show_ok};
use crate::route::{Visit, page};
use crate::session::Admin;
use crate::stop::Shown;

/// How many routes the page shows.
const SHOWN: i64 = 25;

#[derive(Template)]
#[template(path = "site/usage.html")]
struct UsagePage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    totals: SiteUsage,
    logins: Daily,
    sign_ups: Daily,
    endpoints: Endpoints,
}

#[derive(Template)]
#[template(path = "site/callers.html")]
struct CallersPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    callers: Breakdown,
    distinct: usize,
}

pub fn routes() -> [Route; 2] {
    [
        page("/admin/usage", read),
        page("/admin/usage/endpoint", endpoint),
    ]
}

fn summary(totals: &SiteUsage, shown: usize) -> String {
    let SiteUsage {
        requests,
        endpoints,
        ..
    } = totals;
    let told = format!("{requests} requests across {endpoints} endpoints");
    if *endpoints > SHOWN {
        format!("{told}, the busiest {shown} shown")
    } else {
        told
    }
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let (root, now) = (visit.root(), Utc::now());
    let mut work = visit.app.database.begin().await?;
    let totals = work.site_usage().await?;
    let logins = work.logins_per_day(since(now)).await?;
    let sign_ups = work.sign_ups_per_day(since(now)).await?;
    let mut endpoints = Endpoints::new(root, work.busiest_endpoints(SHOWN).await?);
    endpoints.summary = summary(&totals, endpoints.rows.len());
    let title = "Usage & Analytics";
    show_ok(&UsagePage {
        frame: Frame {
            root,
            title,
            icon: "&#x1F4CA;",
        },
        back: Back::to(title, root.to_owned(), "Admin"),
        totals,
        logins: Daily::new(("Connections per day", "logins"), &logins, now),
        sign_ups: Daily::new(("New signups per day", "signups"), &sign_ups, now),
        endpoints,
    })
}

/// A caller by name, with the way to its page.
fn counted(root: &str, caller: Caller) -> Counted {
    let Some(id) = caller.user_id else {
        return ("anonymous".to_owned(), caller.count, None);
    };
    let name = caller.username.unwrap_or_else(|| format!("user #{id}"));
    (name, caller.count, Some(format!("{root}/users/{id}")))
}

async fn endpoint(visit: Visit, _admin: Admin) -> Shown {
    let mut query = visit.call.query();
    let method = query.required("method", &Text::any().at_most(10));
    let path = query.required("path", &Text::any().at_most(200));
    query.finish()?;
    let root = visit.root();
    let mut work = visit.app.database.begin().await?;
    let callers = work.callers((&method, &path)).await?;
    let callers: Vec<Counted> = callers
        .into_iter()
        .map(|caller| counted(root, caller))
        .collect();
    let title = format!("{method} {path}");
    let distinct = callers.len();
    let mut callers = Breakdown::new(("Callers", "requests"), callers);
    callers.empty = "No requests recorded";
    callers.is_capped = false;
    show_ok(&CallersPage {
        frame: Frame {
            root,
            title: &title,
            icon: "&#x1F517;",
        },
        back: Back::to(&title, format!("{root}/usage"), "Usage"),
        callers,
        distinct,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_says_when_routes_are_left_out() {
        let mut totals = SiteUsage {
            requests: 90,
            endpoints: 25,
            logins: 0,
            users: 0,
            active_today: 0,
            active_week: 0,
        };
        let whole = "90 requests across 25 endpoints";
        assert_eq!(summary(&totals, 25), whole);
        totals.endpoints = 26;
        let some = "90 requests across 26 endpoints, the busiest 25 shown";
        assert_eq!(summary(&totals, 25), some);
    }
}

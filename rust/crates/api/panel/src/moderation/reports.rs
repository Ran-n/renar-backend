/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:11.229985
+ Revised: 	2026/12/25 18:17:11.229985
*/

//! What people reported: reviews and profiles, the most reported first.

use askama::Template;
use renar_api_shared::Route;
use renar_platform_database::panel::{FlaggedProfile, FlaggedReview, PanelRole};

use super::Ruling;
use super::contents::Judge;
use crate::html::{Back, Frame, show_ok};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::stop::Shown;
use crate::target::numbered;

const ICON: &str = include_str!("../../templates/icons/flag.svg");

#[derive(Template)]
#[template(path = "moderation/reported_reviews.html")]
struct ReviewsPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    reviews: Vec<FlaggedReview>,
    /// Whether nothing is done to what somebody with a role wrote.
    is_moderator: bool,
}

#[derive(Template)]
#[template(path = "moderation/reported_users.html")]
struct ProfilesPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    users: Vec<FlaggedProfile>,
    is_moderator: bool,
}

pub fn routes() -> [Route; 5] {
    [
        page("/admin/reported-reviews", reviews),
        form("/admin/reported-reviews/{review_id}/delete", delete),
        form("/admin/reported-reviews/{review_id}/dismiss", keep_review),
        page("/admin/reported-users", profiles),
        form("/admin/reported-users/{user_id}/dismiss", keep_profile),
    ]
}

const fn frame<'a>(root: &'a str, title: &'a str) -> Frame<'a> {
    Frame {
        root,
        title,
        icon: ICON,
    }
}

async fn reviews(visit: Visit, admin: Admin) -> Shown {
    let title = "Reported Reviews";
    let mut work = visit.app.database.begin().await?;
    show_ok(&ReviewsPage {
        frame: frame(visit.root(), title),
        back: Back::to(title, visit.root().to_owned(), "Admin"),
        reviews: work.flagged_reviews().await?,
        is_moderator: admin.role != PanelRole::Admin,
    })
}

async fn profiles(visit: Visit, admin: Admin) -> Shown {
    let title = "Reported Users";
    let mut work = visit.app.database.begin().await?;
    show_ok(&ProfilesPage {
        frame: frame(visit.root(), title),
        back: Back::to(title, visit.root().to_owned(), "Admin"),
        users: work.flagged_profiles().await?,
        is_moderator: admin.role != PanelRole::Admin,
    })
}

const fn judge<'a>(visit: &'a Visit, admin: &'a Admin, ruling: &'a Ruling) -> Judge<'a> {
    Judge {
        app: &visit.app,
        moderator: admin.username.as_str(),
        ruling,
    }
}

async fn delete(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "review_id", Ruling::read)?;
    let author = judge(&visit, &admin, &ruling).remove_review(id).await?;
    let who = &admin.username;
    tracing::info!("admin={who} deleted review id={id} author id={author}");
    Ok(visit.go_to("/reported-reviews"))
}

async fn keep_review(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "review_id", Ruling::read)?;
    let told = judge(&visit, &admin, &ruling).clear_review(id).await?;
    let who = &admin.username;
    tracing::info!("admin={who} dismissed {told} report(s) on review id={id}");
    Ok(visit.go_to("/reported-reviews"))
}

async fn keep_profile(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling) = numbered(&mut visit, "user_id", Ruling::read)?;
    let told = judge(&visit, &admin, &ruling).clear_profile(id).await?;
    let who = &admin.username;
    tracing::info!("admin={who} dismissed {told} report(s) on user id={id}");
    Ok(visit.go_to("/reported-users"))
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:14.056386
+ Revised: 	2026/12/28 15:01:06.466388
*/

//! The titles of an account's library, and the calls it made.

use askama::Template;
use renar_api_shared::{Choice, Fields, Whole};
use renar_platform_database::panel::LibraryRow;

use crate::charts::Endpoints;
use crate::html::{Back, Frame, show_ok, spaced};
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::Shown;
use crate::target::{number, person};

const TYPES: Choice<&str> =
    Choice::of(&[("film", "film"), ("tv_show", "tv_show"), ("book", "book")]);
const STATUSES: Choice<&str> = Choice::of(&[
    ("want_to_watch", "want_to_watch"),
    ("watching", "watching"),
    ("paused", "paused"),
    ("completed", "completed"),
    ("dropped", "dropped"),
]);

#[derive(Template)]
#[template(path = "users/library.html")]
struct LibraryPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    username: &'a str,
    label: String,
    rows: Vec<LibraryRow>,
}

#[derive(Template)]
#[template(path = "users/endpoints.html")]
struct EndpointsPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    username: &'a str,
    chart: Endpoints,
}

fn back(visit: &Visit, id: i32) -> String {
    format!("{}/users/{id}", visit.root())
}

/// `GET /admin/users/{user_id}/library`: all of it, or one kind, or one status. A kind goes before
/// a status.
pub async fn read(visit: Visit, _admin: Admin) -> Shown {
    let (mut path, mut query) = (visit.call.path(), visit.call.query());
    let id = path.required("user_id", &Whole::any());
    let media_type = query.optional("media_type", &TYPES);
    let status = query.optional("status", &STATUSES);
    Fields::finish_all([path, query])?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    let status = status.filter(|_| media_type.is_none());
    let title = format!("{} · library", user.username);
    show_ok(&LibraryPage {
        frame: Frame {
            root: visit.root(),
            title: &title,
            icon: "&#x1F4DA;",
        },
        back: Back::to(&title, back(&visit, user.id), "Back to user"),
        username: &user.username,
        label: spaced(media_type.or(status).unwrap_or("all titles")),
        rows: work.library_rows(user.id, (media_type, status)).await?,
    })
}

/// `GET /admin/users/{user_id}/endpoints`: every route the account called.
pub async fn endpoints(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    let title = format!("{} · endpoints", user.username);
    show_ok(&EndpointsPage {
        frame: Frame {
            root: visit.root(),
            title: &title,
            icon: "&#x1F517;",
        },
        back: Back::to(&title, back(&visit, user.id), "Back to user"),
        username: &user.username,
        chart: Endpoints::new(
            (visit.root(), admin.role),
            work.endpoints_of(user.id).await?,
        ),
    })
}

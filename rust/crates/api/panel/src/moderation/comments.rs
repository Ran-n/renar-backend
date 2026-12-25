/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:10.443287
+ Revised: 	2026/12/25 18:17:10.443287
*/

//! `GET /admin/comments`: every comment, the most reported first, and what a moderator does with
//! one.

use askama::Template;
use renar_api_shared::{Fields, Route, Whole};
use renar_platform_database::panel::{FlaggedComment, PanelRole, Person};

use super::Ruling;
use super::contents::Judge;
use crate::html::{Frame, show_ok};
use crate::route::{Visit, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::person;

#[derive(Template)]
#[template(path = "moderation/comments.html")]
struct CommentsPage<'a> {
    frame: Frame<'a>,
    comments: Vec<FlaggedComment>,
    total: i64,
    /// Whose comments are shown, when they are only one's.
    author: Option<Person>,
    /// Whether nothing is done to what somebody with a role wrote.
    is_moderator: bool,
}

impl CommentsPage<'_> {
    /// Where a form on a comment is sent; the list comes back as it was.
    fn at(&self, comment: &FlaggedComment, action: &str) -> String {
        let filter = self.author.as_ref();
        let filter = filter.map_or_else(String::new, |author| format!("?user_id={}", author.id));
        let root = self.frame.root;
        format!("{root}/comments/{}/{action}{filter}", comment.id)
    }
}

pub fn routes() -> [Route; 3] {
    [
        page("/admin/comments", read),
        form("/admin/comments/{comment_id}/delete", delete),
        form("/admin/comments/{comment_id}/dismiss-reports", dismiss),
    ]
}

fn filter(query: &mut Fields) -> Option<i64> {
    query.optional("user_id", &Whole::from(1))
}

async fn read(visit: Visit, admin: Admin) -> Shown {
    let mut query = visit.call.query();
    let author = filter(&mut query);
    query.finish()?;
    let mut work = visit.app.database.begin().await?;
    let author = match author {
        Some(id) => Some(person(&mut work, id).await?),
        None => None,
    };
    let only = author.as_ref().map(|author| author.id);
    let (comments, total) = work.flagged_comments(only).await?;
    show_ok(&CommentsPage {
        frame: Frame {
            root: visit.root(),
            title: "Comment Manager",
            icon: "&#x1F4AC;",
        },
        comments,
        total,
        author,
        is_moderator: admin.role != PanelRole::Admin,
    })
}

/// What a form on a comment brings: which one, the ruling, and the list to go back to.
fn judged(visit: &mut Visit) -> Result<(i64, Ruling, String), Stop> {
    let (mut path, mut query) = (visit.call.path(), visit.call.query());
    let id = path.required("comment_id", &Whole::any());
    let author = filter(&mut query);
    let ruling = Ruling::read(&mut visit.form);
    let form = std::mem::replace(&mut visit.form, Fields::none());
    Fields::finish_all([path, query, form])?;
    let list = author.map_or_else(
        || "/comments".to_owned(),
        |id| format!("/comments?user_id={id}"),
    );
    Ok((id, ruling, list))
}

/// `POST /admin/comments/{comment_id}/delete`
async fn delete(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling, list) = judged(&mut visit)?;
    let judge = Judge {
        app: &visit.app,
        moderator: &admin.username,
        ruling: &ruling,
    };
    let author = judge.remove_comment(id).await?;
    let who = &admin.username;
    tracing::info!("admin={who} deleted comment id={id} author id={author}");
    Ok(visit.go_to(&list))
}

/// `POST /admin/comments/{comment_id}/dismiss-reports`
async fn dismiss(mut visit: Visit, admin: Admin) -> Shown {
    let (id, ruling, list) = judged(&mut visit)?;
    let judge = Judge {
        app: &visit.app,
        moderator: &admin.username,
        ruling: &ruling,
    };
    let told = judge.clear_comment(id).await?;
    let who = &admin.username;
    tracing::info!("admin={who} dismissed {told} report(s) on comment id={id}");
    Ok(visit.go_to(&list))
}

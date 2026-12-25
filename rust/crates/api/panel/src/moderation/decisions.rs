/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:10.605301
+ Revised: 	2026/12/25 18:17:10.605301
*/

//! `GET /admin/decisions`: what was decided, and whether those it falls on were told.

use askama::Template;
use renar_api_shared::Route;
use renar_platform_database::panel::{Action, Decision, Outcome, PanelRole};

use super::reason_label;
use super::resend::{can_resend, is_lost, resend};
use super::sending::Claims;
use crate::html::{Back, Frame, show_ok};
use crate::route::{Visit, button, page};
use crate::session::Admin;
use crate::stop::Shown;
use crate::target::number;

const MOST: i64 = 500;
const RED: &str = "var(--red)";

const fn action_label(action: Action) -> &'static str {
    match action {
        Action::CommentRemoved => "Comment removed",
        Action::ReviewRemoved => "Review removed",
        Action::AccountSuspended => "Account suspended",
        Action::AccountClosed => "Account closed",
        Action::UsernameReset => "Username changed",
        Action::ReviewRightsWithdrawn => "Review rights withdrawn",
        Action::CommentReportDismissed => "Comment report dismissed",
        Action::ReviewReportDismissed => "Review report dismissed",
        Action::ProfileReportDismissed => "Profile report dismissed",
    }
}

/// What became of its letter, and the colour of it.
const fn mail_label(outcome: Outcome) -> (&'static str, &'static str) {
    match outcome {
        Outcome::Pending => ("Sending", "var(--accent)"),
        Outcome::Sent => ("Sent", "var(--green)"),
        Outcome::Failed => ("Failed", RED),
        Outcome::NotConfigured => ("Not sent (no mail key)", RED),
        Outcome::NotNeeded => ("Not needed", "var(--text-2)"),
    }
}

struct Row {
    action: &'static str,
    reason: &'static str,
    mail: (&'static str, &'static str),
    can_resend: bool,
    decision: Decision,
}

#[derive(Template)]
#[template(path = "moderation/decisions.html")]
struct DecisionsPage<'a> {
    frame: Frame<'a>,
    back: Back<'a>,
    rows: Vec<Row>,
    total: i64,
}

pub fn routes() -> [Route; 2] {
    [
        page("/admin/decisions", read),
        button("/admin/decisions/{decision_id}/resend", send_again),
    ]
}

async fn read(visit: Visit, admin: Admin) -> Shown {
    let mut work = visit.app.database.begin().await?;
    let (decisions, total) = work.newest_decisions(MOST).await?;
    let affected: Vec<i32> = decisions.iter().filter_map(|made| made.user_id).collect();
    // Those a moderator can't act on.
    let locked: Vec<i32> = if admin.role == PanelRole::Admin {
        Vec::new()
    } else {
        let holders = work.roles_of(&affected).await?;
        holders.into_iter().map(|(id, _)| id).collect()
    };
    let claims = visit.app.memory::<Claims>();
    let row = |decision: Decision| Row {
        action: action_label(decision.action),
        reason: reason_label(decision.reason),
        mail: if is_lost(&claims, &decision) {
            ("Not confirmed", RED)
        } else {
            mail_label(decision.email_status)
        },
        can_resend: can_resend(&claims, &decision)
            && !decision.user_id.is_some_and(|id| locked.contains(&id)),
        decision,
    };
    show_ok(&DecisionsPage {
        frame: Frame {
            root: visit.root(),
            title: "Moderation Decisions",
            icon: include_str!("../../templates/icons/scales.svg"),
        },
        back: Back::to("Moderation Decisions", visit.root().to_owned(), "Admin"),
        rows: decisions.into_iter().map(row).collect(),
        total,
    })
}

/// `POST /admin/decisions/{decision_id}/resend`
async fn send_again(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "decision_id")?;
    resend(&visit.app, id).await?;
    let who = &admin.username;
    tracing::info!("admin={who} resent the statement of decision id={id}");
    Ok(visit.go_to("/decisions"))
}

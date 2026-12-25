/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.209537
+ Revised: 	2026/12/25 18:37:36.209537
*/

//! `/admin/invites`: the codes that let someone sign up while the site is by invitation only.
//!
//! Whoever has a code can sign up, so it is never logged nor put in an address: a new one waits
//! in memory for the one page that shows it.

mod expiry;
mod shown_once;
mod state;

use askama::Template;
use axum::http::StatusCode;
use renar_api_shared::{Fields, Route, Text};
use renar_platform_database::NewInvite;
use renar_platform_database::panel::{InviteChange, ListedInvite};

use crate::html::{Frame, show_ok};
use crate::one_use::random_token;
use crate::route::{Visit, button, form, page};
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{not_there, number, numbered, refused};
use expiry::moment;
use shown_once::ShownOnce;
use state::{Row, STATES, State};

const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
/// Python converts no longer text to a number.
const MOST_DIGITS: usize = 4300;

pub fn routes() -> [Route; 7] {
    [
        page("/admin/invites", read),
        form("/admin/invites/create", create),
        button("/admin/invites/{code_id}/revoke", revoke),
        button("/admin/invites/{code_id}/restore", restore),
        form("/admin/invites/{code_id}/restore-expiry", renew),
        button("/admin/invites/{code_id}/reset-uses", reset_uses),
        button("/admin/invites/{code_id}/delete", delete),
    ]
}

#[derive(Template)]
#[template(path = "site/invites.html")]
struct InvitesPage<'a> {
    frame: Frame<'a>,
    rows: Vec<Row>,
    /// The code that was just made, on the one page that shows it.
    new_code: Option<String>,
}

impl InvitesPage<'_> {
    /// How many codes are in each state.
    fn counts(&self) -> [(State, usize); 4] {
        STATES.map(|state| {
            let same = self.rows.iter().filter(|row| row.state == state);
            (state, same.count())
        })
    }
}

async fn read(visit: Visit, _admin: Admin) -> Shown {
    let mut query = visit.call.query();
    let token = query.optional("shown", &Text::any());
    query.finish()?;
    let invites = visit.app.database.begin().await?.invites().await?;
    let now = chrono::Utc::now();
    let row = |invite: ListedInvite| Row::new(invite, now);
    let shown = visit.app.memory::<ShownOnce>();
    show_ok(&InvitesPage {
        frame: Frame {
            root: visit.root(),
            title: "Invite Codes",
            icon: "&#x1F4E6;",
        },
        rows: invites.into_iter().map(row).collect(),
        new_code: token.and_then(|token| shown.take(&token)),
    })
}

/// How often a code may be used, as Python's `int` reads it; nothing means for ever.
fn uses(typed: Option<&str>) -> Result<Option<i32>, &'static str> {
    const NO_NUMBER: &str = "max_uses must be a whole number";
    let Some(typed) = typed else {
        return Ok(None);
    };
    let text = renar_model_auth::strip(typed);
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let written = digits.replace('_', "");
    if !digits.split('_').all(is_digits) || written.len() > MOST_DIGITS {
        return Err(NO_NUMBER);
    }
    let written = written.trim_start_matches('0');
    if text.starts_with('-') || written.is_empty() {
        return Err("max_uses must be at least 1");
    }
    let number = written
        .parse()
        .map_err(|_| "max_uses must be at most 2147483647");
    number.map(Some)
}

fn unusable(why: &'static str) -> Stop {
    refused(UNPROCESSABLE, why)
}

fn expiry(form: &mut Fields) -> Option<String> {
    form.optional("expires_at", &Text::any())
}

/// Until when a code is good; nothing means for ever.
fn until(typed: Option<&str>) -> Result<Option<chrono::DateTime<chrono::Utc>>, Stop> {
    let read = |typed| moment(typed).ok_or_else(|| unusable("Invalid expires_at format"));
    typed.map(read).transpose()
}

async fn create(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let max_uses = form.optional("max_uses", &Text::any());
    let expires_at = expiry(&mut form);
    form.finish()?;
    let max_uses = uses(max_uses.as_deref()).map_err(unusable)?;
    let expires_at = until(expires_at.as_deref())?;
    let (code, who) = (random_token::<10>(), &admin.username);
    let new = NewInvite {
        code: &code,
        admin: who,
        max_uses,
        expires_at,
    };
    let mut work = visit.app.database.begin().await?;
    let id = work.add_invite(&new).await?;
    work.commit().await?;
    tracing::info!(
        "admin={who} generated invite id={id} max_uses={max_uses:?} expires={expires_at:?}"
    );
    let token = visit.app.memory::<ShownOnce>().put(code);
    Ok(visit.go_to(&format!("/invites?shown={token}")))
}

/// Changes the code of the address, says so in the log and goes back to the list.
async fn change(visit: &Visit, admin: &Admin, (id, how): (i64, (InviteChange, &str))) -> Shown {
    let (change, done) = how;
    let mut work = visit.app.database.begin().await?;
    if !work.change_invite(id, change).await? {
        return Err(not_there("Invite code not found"));
    }
    work.commit().await?;
    tracing::info!("admin={} {done} invite id={id}", admin.username);
    Ok(visit.go_to("/invites"))
}

async fn revoke(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, (InviteChange::Revoke, "revoked"))).await
}

async fn restore(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, (InviteChange::Restore, "restored"))).await
}

async fn renew(mut visit: Visit, admin: Admin) -> Shown {
    let (id, typed) = numbered(&mut visit, "code_id", expiry)?;
    // A code that isn't there is told before a day that can't be read.
    if !visit.app.database.begin().await?.is_invite(id).await? {
        return Err(not_there("Invite code not found"));
    }
    let renewed = InviteChange::Renew(until(typed.as_deref())?);
    change(&visit, &admin, (id, (renewed, "restored expired"))).await
}

async fn reset_uses(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    let how = (InviteChange::ResetUses, "reset uses on");
    change(&visit, &admin, (id, how)).await
}

async fn delete(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, (InviteChange::Delete, "deleted"))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uses_are_a_number_from_one_or_nothing() {
        assert_eq!(uses(None), Ok(None));
        for (typed, expected) in [("5", 5), (" +1_0 ", 10), ("0002147483647", i32::MAX)] {
            assert_eq!(uses(Some(typed)), Ok(Some(expected)), "{typed}");
        }
        for (typed, why) in [
            ("x", "max_uses must be a whole number"),
            ("5.0", "max_uses must be a whole number"),
            ("1__0", "max_uses must be a whole number"),
            (" ", "max_uses must be a whole number"),
            ("0", "max_uses must be at least 1"),
            ("-99999999999999999999", "max_uses must be at least 1"),
            ("2147483648", "max_uses must be at most 2147483647"),
        ] {
            assert_eq!(uses(Some(typed)), Err(why), "{typed}");
        }
    }
}

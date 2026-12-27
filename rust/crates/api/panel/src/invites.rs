/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:36.209537
+ Revised: 	2026/12/27 23:59:16.768275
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
use chrono::{DateTime, Utc};
use renar_api_shared::{Fields, Route, Text};
use renar_platform_database::NewInvite;
use renar_platform_database::panel::{InviteChange, ListedInvite};

use crate::acting::Acting;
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
    let now = Utc::now();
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

/// How often a code may be used, as somebody typed it; nothing means for ever.
///
/// # Errors
///
/// When it is no number, or one that can't be.
pub fn invite_uses(typed: Option<&str>) -> Result<Option<i32>, Stop> {
    uses(typed.filter(|typed| !typed.is_empty())).map_err(unusable)
}

/// Until when a code is good, as somebody typed it; nothing means for ever.
///
/// # Errors
///
/// When it is no moment.
pub fn invite_until(typed: Option<&str>) -> Result<Option<DateTime<Utc>>, Stop> {
    let read = |typed| moment(typed).ok_or_else(|| unusable("Invalid expires_at format"));
    let typed = typed.filter(|typed| !typed.is_empty());
    typed.map(read).transpose()
}

async fn create(mut visit: Visit, admin: Admin) -> Shown {
    let mut form = std::mem::replace(&mut visit.form, Fields::none());
    let max_uses = form.optional("max_uses", &Text::any());
    let expires_at = expiry(&mut form);
    form.finish()?;
    let max_uses = invite_uses(max_uses.as_deref())?;
    let expires_at = invite_until(expires_at.as_deref())?;
    let code = visit
        .acting(&admin)
        .add_invite(max_uses, expires_at)
        .await?;
    let token = visit.app.memory::<ShownOnce>().put(code);
    Ok(visit.go_to(&format!("/invites?shown={token}")))
}

/// A new code. It never begins with a dash, which a command would read as an option, nor with the
/// other sign. Twelve random bytes, so that this leaves it no easier to guess.
fn new_code() -> String {
    loop {
        let code = random_token::<12>();
        if !code.starts_with(['-', '_']) {
            return code;
        }
    }
}

impl Acting<'_> {
    /// Makes a code to sign up with, for so many uses and until then; nothing means for ever.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_invite(
        self,
        max_uses: Option<i32>,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<String, Stop> {
        let (code, who) = (new_code(), self.who);
        let new = NewInvite {
            code: &code,
            admin: who.name,
            max_uses,
            expires_at,
        };
        let mut work = self.app.database.begin().await?;
        let id = work.add_invite(&new).await?;
        work.commit().await?;
        tracing::info!(
            "admin={who} generated invite id={id} max_uses={max_uses:?} expires={expires_at:?}"
        );
        Ok(code)
    }

    /// Changes a code or deletes it.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    pub async fn change_invite(self, id: i64, change: InviteChange) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        if !work.change_invite(id, change).await? {
            return Err(not_there("Invite code not found"));
        }
        work.commit().await?;
        let done = match change {
            InviteChange::Revoke => "revoked",
            InviteChange::Restore => "restored",
            InviteChange::Renew(_) => "restored expired",
            InviteChange::ResetUses => "reset uses on",
            InviteChange::Delete => "deleted",
        };
        tracing::info!("admin={} {done} invite id={id}", self.who);
        Ok(())
    }
}

/// Changes the code of the address and goes back to the list.
async fn change(visit: &Visit, admin: &Admin, (id, how): (i64, InviteChange)) -> Shown {
    visit.acting(admin).change_invite(id, how).await?;
    Ok(visit.go_to("/invites"))
}

async fn revoke(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, InviteChange::Revoke)).await
}

async fn restore(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, InviteChange::Restore)).await
}

async fn renew(mut visit: Visit, admin: Admin) -> Shown {
    let (id, typed) = numbered(&mut visit, "code_id", expiry)?;
    // A code that isn't there is told before a day that can't be read.
    if !visit.app.database.begin().await?.is_invite(id).await? {
        return Err(not_there("Invite code not found"));
    }
    let renewed = InviteChange::Renew(invite_until(typed.as_deref())?);
    change(&visit, &admin, (id, renewed)).await
}

async fn reset_uses(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, InviteChange::ResetUses)).await
}

async fn delete(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "code_id")?;
    change(&visit, &admin, (id, InviteChange::Delete)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_begins_with_a_letter_or_a_digit() {
        for _ in 0..5000 {
            let code = new_code();
            assert!(code.starts_with(|first: char| first.is_ascii_alphanumeric()));
            assert_eq!(code.len(), 16);
        }
    }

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

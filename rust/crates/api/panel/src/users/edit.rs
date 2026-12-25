/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:17:13.954028
+ Revised: 	2026/12/25 21:08:14.211819
*/

//! The name, address and password of an account, and the smaller things an admin resets in one.

use axum::http::StatusCode;
use renar_api_account::{forget_codes, hashed, name_is_held};
use renar_api_shared::{ApiError, App, Fields, Text};
use renar_model_auth::{NameProblem, normalize_email, strip, username_key};
use renar_model_guard::Subject;
use renar_platform_database::panel::{Action, Person};
use renar_platform_database::{Failure, IDENTITY_INDEXES, Work};

use super::back_to;
use crate::acting::Acting;
use crate::moderation::{Measure, Ruling, close, record};
use crate::route::Visit;
use crate::session::Admin;
use crate::stop::{Shown, Stop};
use crate::target::{number, numbered, person, refused};

const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// What changes about an account.
pub struct Edit {
    /// The new name, if it gets one.
    pub username: Option<String>,
    /// The new address, if it gets one.
    pub email: Option<String>,
    /// Why, when the new name is a measure.
    pub ruling: Ruling,
}

impl Edit {
    fn read(form: &mut Fields) -> Self {
        Self {
            username: form.optional("username", &Text::any()),
            email: form.optional("email", &Text::any()),
            ruling: Ruling::read(form),
        }
    }
}

/// The new name; `None` when it stays.
async fn new_name(
    app: &App,
    work: &mut Work,
    (user, wished): (&Person, Option<&str>),
) -> Result<Option<String>, Stop> {
    let Some(name) = wished.map(strip).filter(|name| *name != user.username) else {
        return Ok(None);
    };
    if !(3..=50).contains(&name.chars().count()) || name.contains('\0') {
        return Err(refused(UNPROCESSABLE, "Username must be 3-50 characters"));
    }
    if name.contains('@') {
        return Err(refused(UNPROCESSABLE, "Username must not contain @"));
    }
    if let Some(problem) = NameProblem::of(name) {
        return Err(ApiError::Explained(UNPROCESSABLE, problem.to_string()).into());
    }
    let key = username_key(name);
    // Another spelling of the account's own name is always free.
    if key != username_key(&user.username) && name_is_held(app, work, &key).await? {
        return Err(refused(StatusCode::CONFLICT, "Username already taken"));
    }
    Ok(Some(name.to_owned()))
}

/// Whether it reads as an address: one `@`, a dot in what follows, and no space.
pub fn is_address(text: &str) -> bool {
    let is_part = |part: &str| !part.is_empty() && !part.contains(renar_model_auth::is_space);
    text.split_once('@').is_some_and(|(name, place)| {
        let dotted = place.char_indices().filter(|(_, sign)| *sign == '.');
        let mut cuts = dotted.map(|(at, _)| (at, at + 1));
        is_part(name)
            && is_part(place)
            && !place.contains('@')
            && cuts.any(|(before, after)| before > 0 && after < place.len())
    })
}

/// The new address; `None` when it stays.
async fn new_address(
    work: &mut Work,
    (user, wished): (&Person, Option<&str>),
) -> Result<Option<String>, Stop> {
    let wished = wished.map(normalize_email);
    let Some(email) = wished.filter(|email| *email != user.email) else {
        return Ok(None);
    };
    if !is_address(&email) {
        return Err(refused(UNPROCESSABLE, "Invalid email address"));
    }
    if work.account_by_email(&email).await?.is_some() {
        return Err(refused(StatusCode::CONFLICT, "Email already taken"));
    }
    Ok(Some(email))
}

fn taken_since(failure: Failure) -> Stop {
    if failure.is_duplicate_of(IDENTITY_INDEXES) {
        refused(StatusCode::CONFLICT, "Username or email already taken")
    } else {
        failure.into()
    }
}

/// `POST /admin/users/{user_id}/edit`
pub async fn edit(mut visit: Visit, admin: Admin) -> Shown {
    let (id, edit) = numbered(&mut visit, "user_id", Edit::read)?;
    visit.acting(&admin).edit_account(id, &edit).await?;
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/password`
pub async fn set_password(mut visit: Visit, admin: Admin) -> Shown {
    let read = |form: &mut Fields| form.required("new_password", &Text::any());
    let (id, password) = numbered(&mut visit, "user_id", read)?;
    visit.acting(&admin).set_password(id, password).await?;
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/cancel-deletion`
pub async fn keep(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    visit.acting(&admin).keep_account(id).await?;
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/reset-login-limit`: forgets every wrong guess that keeps the
/// account's owner waiting. Only this server's memory has them.
pub async fn forget_failures(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    let mut work = visit.app.database.begin().await?;
    let user = person(&mut work, id).await?;
    for subject in [
        Subject::typed(&user.username),
        Subject::typed(&user.email),
        Subject::Login(user.id),
        Subject::PasswordAgain(user.id),
        Subject::AuthenticatorCode(user.id),
        Subject::panel(&user.username),
    ] {
        visit.app.budgets.reset(&subject);
    }
    let who = &admin.username;
    tracing::info!("admin={who} reset login rate limit for user id={id}");
    Ok(back_to(&visit, id))
}

/// `POST /admin/users/{user_id}/reset-onboarding`
pub async fn repeat_welcome(mut visit: Visit, admin: Admin) -> Shown {
    let id = number(&mut visit, "user_id")?;
    visit.acting(&admin).repeat_welcome(id).await?;
    Ok(back_to(&visit, id))
}

impl Acting<'_> {
    /// Gives the account a new name, a new address or both. With a reason, the new name is a
    /// measure, and its owner is told.
    ///
    /// # Errors
    ///
    /// When it isn't there, or the name, the address or the reason can't be used.
    pub async fn edit_account(self, id: i64, edit: &Edit) -> Result<(), Stop> {
        let (app, mut work) = (self.app, self.app.database.begin().await?);
        let old = person(&mut work, id).await?;
        let name = new_name(app, &mut work, (&old, edit.username.as_deref())).await?;
        let email = new_address(&mut work, (&old, edit.email.as_deref())).await?;
        let reason = match name {
            Some(_) => edit.ruling.optional_reason(Action::UsernameReset)?,
            None => None,
        };
        let mut user = old.clone();
        if let Some(name) = name {
            let renamed = work.rename(old.id, (&name, &username_key(&name))).await;
            renamed.map_err(taken_since)?;
            user.username = name;
        }
        if let Some(email) = email {
            let moved = work.replace_email(old.id, &email).await;
            moved.map_err(taken_since)?;
            // The account is held by that change, so no code is used in between.
            forget_codes(&mut work, old.id).await?;
            user.email = email;
        }
        let mut due = Vec::new();
        if let Some(reason) = reason {
            let mut measure = Measure::on(&user, (Action::UsernameReset, reason));
            measure.details = &edit.ruling.details;
            measure.content = Some(&old.username);
            measure.renamed = Some((&old.username, &user.username));
            due.push(record(&mut work, self.who, &measure).await?);
        }
        close(app, work, due).await?;
        let who = self.who;
        tracing::info!("admin={who} edited user id={id} (username/email)");
        Ok(())
    }

    /// Gives the account a new password. Its paired phones go with the old one.
    ///
    /// # Errors
    ///
    /// When it isn't there, or the password is too short or too long.
    pub async fn set_password(self, id: i64, password: String) -> Result<(), Stop> {
        let user = person(&mut self.app.database.begin().await?, id).await?;
        if password.chars().count() < 8 || password.len() > 72 {
            return Err(refused(UNPROCESSABLE, "Password must be 8-72 characters"));
        }
        // Making it takes long: no connection waits for it.
        let hash = hashed(self.app, password).await?;
        let mut work = self.app.database.begin().await?;
        work.change_password(user.id, &hash).await?;
        work.commit().await?;
        tracing::info!("admin={} reset password for user id={id}", self.who);
        Ok(())
    }

    /// Keeps an account that asked to be deleted.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    pub async fn keep_account(self, id: i64) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        work.set_deletion(user.id, None).await?;
        work.commit().await?;
        let who = self.who;
        tracing::info!("admin={who} cancelled pending deletion for user id={id}");
        Ok(())
    }

    /// Has the app welcome the account's owner again.
    ///
    /// # Errors
    ///
    /// When it isn't there.
    pub async fn repeat_welcome(self, id: i64) -> Result<(), Stop> {
        let mut work = self.app.database.begin().await?;
        let user = person(&mut work, id).await?;
        work.repeat_welcome(user.id).await?;
        work.commit().await?;
        tracing::info!("admin={} reset onboarding for user id={id}", self.who);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_has_a_name_and_a_dotted_place() {
        for good in ["a@b.c", "a.b@c.d.e", "é@b.c", "a@.b.c"] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "a", "a@b", "@b.c", "a@b.", "a@.b", "a b@c.d", "a@b@c.d", "a@b .c", "",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
    }
}

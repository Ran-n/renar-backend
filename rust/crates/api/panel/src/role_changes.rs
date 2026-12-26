/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:01.729947
+ Revised: 	2026/12/26 01:26:05.610482
*/

//! Who has a role in the panel, and clearing a lost authenticator. Only the server's operator does
//! these: the panel has no page for them.
//!
//! The panel always keeps an admin; one who is banned counts here, as on the Python server, though
//! not when somebody is banned. Every change that could take the last one away holds the
//! admins' rows first, so of two at once the second sees what the first left.

use axum::http::StatusCode;
use renar_api_shared::ApiError;
use renar_model_auth::username_key;
use renar_platform_database::panel::PanelRole;
use renar_platform_database::{Account, Work};

use crate::acting::Acting;
use crate::moderation::accounts::last_admin;
use crate::settings::quoted;
use crate::stop::Stop;
use crate::target::not_there;

fn refused(why: String) -> Stop {
    ApiError::Explained(StatusCode::CONFLICT, why).into()
}

async fn named(work: &mut Work, name: &str) -> Result<Account, Stop> {
    let found = work.account_by_key(&username_key(name)).await?;
    found.ok_or_else(|| {
        let why = format!("no account is called {}", quoted(name));
        ApiError::Explained(StatusCode::NOT_FOUND, why).into()
    })
}

impl Acting<'_> {
    /// The account of this name, in any case or look-alike spelling.
    ///
    /// # Errors
    ///
    /// When there is none.
    pub async fn account_named(self, name: &str) -> Result<Account, Stop> {
        named(&mut self.app.database.begin().await?, name).await
    }

    /// Gives the account a role, or changes the one it has. Says what happened.
    ///
    /// # Errors
    ///
    /// When it isn't there, is banned or about to be deleted, or no admin would be left.
    pub async fn grant_role(self, name: &str, role: PanelRole) -> Result<String, Stop> {
        let mut work = self.app.database.begin().await?;
        let id = named(&mut work, name).await?.id;
        let is_last = work.is_last_admin(id).await?;
        // Held, so that a ban or a deletion at the same moment is seen or waits.
        work.lock_person(id).await?;
        let user = work.account(id).await?;
        let user = user.ok_or_else(|| not_there("User not found"))?;
        if user.banned {
            return Err(refused(format!("{name} is banned")));
        }
        if user.deletion_requested_at.is_some() {
            return Err(refused(format!("{name} is pending deletion")));
        }
        let to = role.name();
        let change = match work.lock_role(id).await? {
            Some(present) if present == role => {
                return Ok(format!("{name} already has the {to} role"));
            }
            Some(_) if is_last => return Err(last_admin(name)),
            Some(present) => format!("changed {} to {to}", present.name()),
            None => format!("granted {to}"),
        };
        work.set_role(id, to).await?;
        work.commit().await?;
        tracing::warn!("admin={} role {change} for user id={id}", self.who);
        Ok(format!("{name}: {change}"))
    }

    /// Takes the account's role away. Its sessions in the panel end with it, and its paired phones
    /// go. Says what happened.
    ///
    /// # Errors
    ///
    /// When it isn't there, has no role, or is the last admin.
    pub async fn revoke_role(self, name: &str) -> Result<String, Stop> {
        let mut work = self.app.database.begin().await?;
        let id = named(&mut work, name).await?.id;
        let is_last = work.is_last_admin(id).await?;
        let Some(role) = work.lock_role(id).await? else {
            return Err(refused(format!("{name} has no admin role")));
        };
        if is_last {
            return Err(last_admin(name));
        }
        work.remove_role(id).await?;
        work.commit().await?;
        let role = role.name();
        tracing::warn!("admin={} revoked role {role} from user id={id}", self.who);
        Ok(format!("{name}: revoked {role}"))
    }

    /// Forgets the account's authenticator, a set-up under way, its recovery codes and its paired
    /// phones, for a phone that was lost: with or without an authenticator, it may be one that
    /// opens the panel by itself. The account's sessions there end. Says what happened.
    ///
    /// # Errors
    ///
    /// When it isn't there or has none of them.
    pub async fn reset_authenticator(self, name: &str) -> Result<String, Stop> {
        let mut work = self.app.database.begin().await?;
        let id = named(&mut work, name).await?.id;
        // Held, so that a phone being paired meanwhile goes too.
        work.lock_account(id).await?;
        let is_cleared = work.clear_authenticator(id).await?;
        let phones = work.forget_phones(id).await?;
        let mut done = Vec::new();
        if is_cleared {
            done.push("authenticator cleared; it is set up again at the next sign-in".to_owned());
        }
        if phones > 0 {
            done.push(format!("paired phones removed: {phones}"));
        }
        if done.is_empty() {
            let why = format!("{name} has no authenticator and no paired phone");
            return Err(refused(why));
        }
        work.commit().await?;
        let done = done.join("; ");
        tracing::warn!("admin={} reset user id={id}: {done}", self.who);
        Ok(format!("{name}: {done}"))
    }
}

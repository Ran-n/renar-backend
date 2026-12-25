/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:52:01.914595
+ Revised: 	2026/12/25 20:06:22.141117
*/

//! Making an account for someone, as the server's operator does.

use axum::http::StatusCode;
use renar_api_account::{hashed, name_is_held, new_password, new_username};
use renar_api_shared::{ApiError, Email, Problem, Rule};
use renar_model_auth::{normalize_email, username_key};
use renar_platform_database::{IDENTITY_INDEXES, NewAccount};
use serde_json::Value;

use crate::acting::Acting;
use crate::stop::Stop;
use crate::target::refused;

const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// What the sign-up form would take. What was given is never repeated: one of them is a password.
fn checked<R: Rule>(field: &str, rule: &R, given: &str) -> Result<R::Out, Stop> {
    let refused = |problems: Vec<Problem>| {
        let why = problems.first().map_or("", Problem::message);
        ApiError::Explained(UNPROCESSABLE, format!("{field}: {why}")).into()
    };
    rule.read(&Value::from(given)).map_err(refused)
}

impl Acting<'_> {
    /// Makes an account by the rules of the sign-up form, but asks for nothing that only a
    /// stranger needs: no check that it is a person, no invite, no open registration and no code.
    /// Whoever makes it vouches for the address, which counts as confirmed though nobody proved
    /// it, and nobody accepted the terms. Gives its number and its name.
    ///
    /// # Errors
    ///
    /// When the form would refuse something, or the name or the address can't be had.
    pub async fn create_account(
        self,
        (username, email): (&str, &str),
        password: &str,
    ) -> Result<(i32, String), Stop> {
        let username = checked("username", &new_username(), username)?;
        let email = normalize_email(&checked("email", &Email, email)?);
        let password = checked("password", &new_password(), password)?;
        let key = username_key(&username);
        let mut work = self.app.database.begin().await?;
        if work.email_is_taken(&email).await? || name_is_held(self.app, &mut work, &key).await? {
            let why = "username or email already taken (or the username was released too recently)";
            return Err(refused(UNPROCESSABLE, why));
        }
        let new = NewAccount {
            username: &username,
            username_key: &key,
            email: &email,
            password_hash: &hashed(self.app, password).await?,
            is_waved_through: true,
            terms_accepted_at: None,
        };
        let id = work.add_account(&new).await.map_err(|failure| {
            if failure.is_duplicate_of(IDENTITY_INDEXES) {
                refused(UNPROCESSABLE, "username or email already taken")
            } else {
                failure.into()
            }
        })?;
        work.commit().await?;
        tracing::info!("admin={} created user id={id}", self.who);
        Ok((id, username))
    }
}

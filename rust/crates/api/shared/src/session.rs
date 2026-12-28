/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.279215
+ Revised: 	2026/12/28 04:43:52.876899
*/

//! Who is signed in: the bearer token of a request.

use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use chrono::{TimeDelta, Utc};
use renar_model_auth::{Access, read_access, session_hash};
use renar_platform_database::{Account, Work};

use crate::{ApiError, App, Asked};

const NOBODY: &str = "Not authenticated";
const NO_LONGER: &str = "Invalid or expired token";
/// The refusal of a banned account.
const BANNED: &str = "This account has been banned";
/// An account's last request is written down once in this time: nothing needs it more exact, and
/// it would be a write on every request.
const TOUCH_AFTER: TimeDelta = TimeDelta::minutes(15);

/// The token after `Bearer`; `None` when there is none of that kind.
fn bearer(asked: &Asked) -> Option<String> {
    let header = asked.header(AUTHORIZATION)?;
    let (scheme, token) = header.split_once(' ').unwrap_or((&header, ""));
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim().to_owned())
}

/// Whether a session has ended: every one from before the password was changed, and every one from
/// before an authenticator was turned on but the one that did it, whose app got no new token.
fn is_over(account: &Account, (token, access): (&str, Access)) -> bool {
    let is_older = |moment: Option<_>| moment.is_some_and(|moment| access.is_older_than(moment));
    let is_kept = || account.kept_session.as_deref() == Some(session_hash(token).as_slice());
    is_older(account.password_changed_at) || (is_older(account.sessions_since) && !is_kept())
}

impl App {
    /// The bearer token of a request.
    ///
    /// # Errors
    ///
    /// When it has none.
    pub fn bearer(asked: &Asked) -> Result<String, ApiError> {
        bearer(asked).ok_or(ApiError::SignedOut(NOBODY))
    }

    fn access(&self, token: &str) -> Option<Access> {
        let read = read_access(token, self.settings.secret_key.expose(), Utc::now());
        read.inspect_err(|error| tracing::debug!("a bearer token isn't usable: {error}"))
            .ok()
    }

    /// Whether a request has a token that is good by itself, without asking the database about its
    /// account: who may send a file ([`crate::Route::long_bodies`]).
    #[must_use]
    pub fn has_token(&self, asked: &Asked) -> bool {
        self.token_user(asked).is_some()
    }

    /// The account a request's token names, without asking the database whether it exists.
    pub(crate) fn token_user(&self, asked: &Asked) -> Option<i32> {
        Some(self.access(&bearer(asked)?)?.user_id)
    }

    /// The account that is signed in, and the transaction it was read in.
    ///
    /// # Errors
    ///
    /// When nobody is, not any more, or the account is banned.
    pub async fn signed_in(&self, asked: &Asked) -> Result<(Work, Account), ApiError> {
        let (work, account) = self.token_owner(asked).await?;
        if account.banned {
            return Err(ApiError::Refused(StatusCode::FORBIDDEN, BANNED));
        }
        self.touch(work, account).await
    }

    /// The same, also for a banned account: it keeps the right to a copy of its data.
    ///
    /// # Errors
    ///
    /// When nobody is signed in, or not any more.
    pub async fn signed_in_even_banned(&self, asked: &Asked) -> Result<(Work, Account), ApiError> {
        let (work, account) = self.token_owner(asked).await?;
        self.touch(work, account).await
    }

    /// The account of the request's token, which must still be good.
    async fn token_owner(&self, asked: &Asked) -> Result<(Work, Account), ApiError> {
        let token = Self::bearer(asked)?;
        let access = self.access(&token).ok_or(ApiError::SignedOut(NO_LONGER))?;
        let mut work = self.database.begin().await?;
        let account = work
            .account(access.user_id)
            .await?
            .ok_or(ApiError::SignedOut(NO_LONGER))?;
        if is_over(&account, (&token, access)) {
            return Err(ApiError::SignedOut(NO_LONGER));
        }
        Ok((work, account))
    }

    async fn touch(&self, mut work: Work, account: Account) -> Result<(Work, Account), ApiError> {
        let now = Utc::now();
        if account
            .last_active_at
            .is_some_and(|last| now - last < TOUCH_AFTER)
        {
            return Ok((work, account));
        }
        work.touch(account.id, now).await?;
        work.commit().await?;
        Ok((self.database.begin().await?, account))
    }
}

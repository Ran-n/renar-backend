/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.314408
+ Revised: 	2026/12/25 15:40:59.838551
*/

//! An account as its owner sees it, and `GET /auth/me`: the app asks it to see whether its token
//! is still good.

mod look;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, App, Call, json, moment, some_moment};
use renar_platform_database::{Account, SiteSettings};
use serde::Serialize;
use serde_json::Value;

use crate::login::days_since;
use look::Look;

/// An account as its owner sees it. The order of the parts and their fields is part of the
/// contract.
#[derive(Serialize)]
struct Me<'a> {
    #[serde(flatten)]
    identity: Identity<'a>,
    #[serde(flatten)]
    standing: Standing,
    #[serde(flatten)]
    look: Look<'a>,
}

#[derive(Serialize)]
struct Identity<'a> {
    id: i32,
    username: &'a str,
    email: &'a str,
    language: &'a str,
    avatar: Option<String>,
    #[serde(serialize_with = "moment")]
    created_at: DateTime<Utc>,
    #[serde(serialize_with = "some_moment")]
    premium_until: Option<DateTime<Utc>>,
    is_premium: bool,
    email_confirmed: bool,
    pending_email: Option<&'a str>,
    email_confirmation_bypassed: bool,
    grace_days_remaining: Option<i64>,
}

#[derive(Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the answer's own fields"
)]
struct Standing {
    #[serde(serialize_with = "some_moment")]
    deletion_requested_at: Option<DateTime<Utc>>,
    deletion_grace_days_remaining: Option<i64>,
    verified: bool,
    verification_requested: bool,
    can_review: bool,
    is_reviewer: bool,
    is_tester: bool,
    badge: Option<&'static str>,
}

impl<'a> Me<'a> {
    /// What its row says. The days left and the right to write reviews stay out: only
    /// `GET /auth/me` tells them.
    fn stored(account: &'a Account) -> Self {
        Self {
            identity: identity(account),
            standing: standing(account),
            look: Look::of(account),
        }
    }

    fn whole(account: &'a Account, site: &SiteSettings) -> Self {
        let mut me = Self::stored(account);
        let grace = left(site.email_confirmation_grace_days, account.created_at);
        me.identity.grace_days_remaining = (!account.email_confirmed).then_some(grace);
        me.standing.deletion_grace_days_remaining = account
            .deletion_requested_at
            .map(|asked| left(site.deletion_grace_days, asked));
        me.standing.can_review = account.can_review;
        me.standing.is_reviewer = account.can_review;
        me
    }
}

/// The account that is signed in.
pub async fn me(call: Call) -> Answer {
    let (_, account) = call.app.signed_in(&call.asked).await?;
    json(StatusCode::OK, &Me::whole(&account, &call.app.site()))
}

/// An account as it is stored now, the answer to a change of it.
///
/// # Errors
///
/// When the database fails, or the account was deleted since.
pub async fn account_as_stored(app: &App, id: i32) -> Result<Value, ApiError> {
    let account = app.database.begin().await?.account(id).await?;
    let gone = || ApiError::Crash(format!("account {id} is gone right after its change"));
    let account = account.ok_or_else(gone)?;
    serde_json::to_value(Me::stored(&account)).map_err(|error| ApiError::Crash(error.to_string()))
}

/// Where a stored picture is, by its hash.
fn picture(hash: Option<&String>) -> Option<String> {
    hash.map(|hash| format!("/images/{hash}"))
}

/// Days left of `days` that began at a moment.
fn left(days: i32, since: DateTime<Utc>) -> i64 {
    (i64::from(days) - days_since(since, Utc::now())).max(0)
}

fn identity(account: &Account) -> Identity<'_> {
    Identity {
        id: account.id,
        username: &account.username,
        email: &account.email,
        language: &account.language,
        avatar: picture(account.avatar_hash.as_ref()),
        created_at: account.created_at,
        premium_until: account.premium_until,
        is_premium: account.is_premium(Utc::now()),
        // While a new address waits for its code the app must ask for one.
        email_confirmed: account.email_confirmed && account.pending_email.is_none(),
        pending_email: account.pending_email.as_deref(),
        email_confirmation_bypassed: account.email_confirmation_bypassed,
        grace_days_remaining: None,
    }
}

fn standing(account: &Account) -> Standing {
    let badge = if account.verified {
        "verified"
    } else {
        "premium"
    };
    Standing {
        deletion_requested_at: account.deletion_requested_at,
        deletion_grace_days_remaining: None,
        verified: account.verified,
        verification_requested: account.verification_requested,
        can_review: false,
        is_reviewer: false,
        is_tester: account.tester_since.is_some(),
        badge: account.is_premium(Utc::now()).then_some(badge),
    }
}

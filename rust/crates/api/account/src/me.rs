/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:49.314408
+ Revised: 	2026/12/25 14:35:49.314408
*/

//! `GET /auth/me`: the account that is signed in. The app asks it to see whether its token still
//! is.

mod look;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, Call, json, moment, some_moment};
use renar_platform_database::{Account, SiteSettings};
use serde::Serialize;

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

/// The account that is signed in.
pub async fn me(call: Call) -> Answer {
    let (_, account) = call.app.signed_in(&call.asked).await?;
    let site = call.app.site();
    let me = Me {
        identity: identity(&account, &site),
        standing: standing(&account, &site),
        look: Look::of(&account),
    };
    json(StatusCode::OK, &me)
}

/// Where a stored picture is, by its hash.
fn picture(hash: Option<&String>) -> Option<String> {
    hash.map(|hash| format!("/images/{hash}"))
}

/// Days left of `days` that began at a moment.
fn left(days: i32, since: DateTime<Utc>) -> i64 {
    (i64::from(days) - days_since(since, Utc::now())).max(0)
}

fn is_premium(account: &Account) -> bool {
    account
        .premium_until
        .is_some_and(|until| until > Utc::now())
}

fn identity<'a>(account: &'a Account, site: &SiteSettings) -> Identity<'a> {
    let grace = || left(site.email_confirmation_grace_days, account.created_at);
    Identity {
        id: account.id,
        username: &account.username,
        email: &account.email,
        language: &account.language,
        avatar: picture(account.avatar_hash.as_ref()),
        created_at: account.created_at,
        premium_until: account.premium_until,
        is_premium: is_premium(account),
        // While a new address waits for its code the app must ask for one.
        email_confirmed: account.email_confirmed && account.pending_email.is_none(),
        pending_email: account.pending_email.as_deref(),
        email_confirmation_bypassed: account.email_confirmation_bypassed,
        grace_days_remaining: (!account.email_confirmed).then(grace),
    }
}

fn standing(account: &Account, site: &SiteSettings) -> Standing {
    let badge = if account.verified {
        "verified"
    } else {
        "premium"
    };
    let asked = account.deletion_requested_at;
    Standing {
        deletion_requested_at: asked,
        deletion_grace_days_remaining: asked.map(|asked| left(site.deletion_grace_days, asked)),
        verified: account.verified,
        verification_requested: account.verification_requested,
        can_review: account.can_review,
        is_reviewer: account.can_review,
        is_tester: account.tester_since.is_some(),
        badge: is_premium(account).then_some(badge),
    }
}

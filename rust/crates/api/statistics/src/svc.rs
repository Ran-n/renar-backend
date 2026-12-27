/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:08:59.820347
+ Revised: 	2026/12/27 23:59:18.483181
*/

//! `/svc`: the website's server shares this server's bans, so an address banned at either is
//! banned at both. Only the shared secret opens it; to anyone else there is no such page. It
//! isn't under `/internal/`, which is bait.

mod address;
mod failures;

pub use address::canonical as canonical_address;

use std::collections::BTreeMap;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{Answer, ApiError, Call, Fields, Text, json};
use serde::Serialize;
use subtle::ConstantTimeEq;

use failures::{MOST_PER_MINUTE, SecretFailures};

const SECRET_HEADER: &str = "x-internal-secret";

#[derive(Serialize)]
struct Bans {
    ips: Vec<String>,
    temp_bans: BTreeMap<String, f64>,
}

#[derive(Serialize)]
struct Done {
    status: &'static str,
}

#[derive(Serialize)]
struct Struck {
    permanent: bool,
    banned_until: Option<f64>,
}

/// Whether the request has the secret. None configured, none opens.
fn has_secret(call: &Call) -> bool {
    let expected = call.app.settings.internal_service_secret.expose();
    let given = call.asked.header(SECRET_HEADER).unwrap_or_default();
    let is_same = bool::from(given.as_bytes().ct_eq(expected.as_bytes()));
    !expected.is_empty() && is_same
}

/// Refuses a caller without the secret, and bans one that keeps guessing: the route always
/// resolves, so the guard's own count of unknown paths never sees it.
async fn require_secret(call: &Call) -> Result<(), ApiError> {
    if has_secret(call) {
        return Ok(());
    }
    let app = &call.app;
    let address = app.client_ip(&call.asked);
    let is_sent = call.asked.header(SECRET_HEADER).is_some();
    let configured = !app.settings.internal_service_secret.expose().is_empty();
    tracing::warn!(
        "svc auth rejected for {address}: header_present={is_sent} configured={configured}"
    );
    // The website's server is on this machine: a stale secret there must not ban it.
    let is_exempt = app.site().exempt_ips.contains(&address);
    if !is_exempt && app.memory::<SecretFailures>().is_over(&address) {
        let reason = format!("repeated invalid /svc auth: >{MOST_PER_MINUTE}/min");
        // One offence, however many wrong ones come at once.
        app.punish(&address, &reason).await;
    }
    Err(ApiError::Refused(StatusCode::NOT_FOUND, "Not Found"))
}

/// A moment as seconds since 1970.
#[expect(
    clippy::cast_precision_loss,
    reason = "microseconds of this century fit a float"
)]
fn seconds(moment: DateTime<Utc>) -> f64 {
    moment.timestamp_micros() as f64 / 1e6
}

/// Every ban in force. Not paged: the website reads the whole set when it starts, and a page
/// would leave the rest unbanned there.
pub async fn bans(call: Call) -> Answer {
    require_secret(&call).await?;
    let database = &call.app.database;
    let ips = database.banned_ips().await?;
    let temporary = database.temporary_bans(Utc::now()).await?;
    let temp_bans = temporary.into_iter();
    let temp_bans = temp_bans.map(|(address, until)| (address, seconds(until)));
    json(
        StatusCode::OK,
        &Bans {
            ips,
            temp_bans: temp_bans.collect(),
        },
    )
}

/// The address and the reason of a ban or a strike.
struct Offence {
    address: String,
    reason: String,
}

async fn offence(call: &mut Call) -> Result<Offence, ApiError> {
    let sent = call.json().await?;
    require_secret(call).await?;
    let mut fields: Fields = sent.fields();
    let given = fields.required("ip", &Text::storable().then(address::check));
    let reason = fields.required("reason", &Text::storable());
    fields.finish()?;
    let address = address::canonical(&given).unwrap_or_default();
    Ok(Offence { address, reason })
}

/// Bans an address for good.
pub async fn ban(mut call: Call) -> Answer {
    let offence = offence(&mut call).await?;
    let banned = call.app.ban_address(&offence.address, &offence.reason);
    banned.await?;
    json(StatusCode::OK, &Done { status: "ok" })
}

/// Counts an offence, so a scanner that only ever meets the website still ends banned for good.
pub async fn strike(mut call: Call) -> Answer {
    let offence = offence(&mut call).await?;
    let struck = call.app.offence(&offence.address, &offence.reason).await?;
    json(
        StatusCode::OK,
        &Struck {
            permanent: struck.until.is_none(),
            banned_until: struck.until.map(seconds),
        },
    )
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:20.550033
+ Revised: 	2026/12/25 20:36:49.494847
*/

//! Whether whoever signs up is a person: Cloudflare's Turnstile check.
//!
//! Its page must come from a host name registered with Cloudflare, which an app on a phone hasn't
//! got. So the server shows it: the app begins a session, opens the page, the page reports the
//! token here, and the app asks for it.

use axum::http::StatusCode;
use data_encoding::BASE64URL_NOPAD;
use renar_api_shared::{Answer, ApiError, Call, Flag, Text, json, not_kept, page, plain};
use renar_platform_database::SiteSettings;
use renar_platform_settings::TurnstileKeys;
use serde::Serialize;

use crate::pages::{Place, widget};

/// Cloudflare's own limit.
const LONGEST_TOKEN: usize = 2048;
const NO_CHECK: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Turnstile is not configured");

#[derive(Serialize)]
struct Session {
    session_id: String,
    site_key: String,
}

#[derive(Serialize)]
struct Reported {
    token: Option<String>,
}

/// The keys for the host name the request was sent to. Those for development count only for a
/// request from this PC, since anyone can write the host name.
pub fn keys(call: &Call, site: &SiteSettings) -> TurnstileKeys {
    let host = call.asked.host_name();
    let settings = &call.app.settings;
    if is_from_here(call) && site.turnstile_dev_hostnames.contains(&host) {
        settings.dev_turnstile.clone()
    } else {
        settings.turnstile.clone()
    }
}

fn is_from_here(call: &Call) -> bool {
    let peer: Option<std::net::IpAddr> = call.asked.peer.parse().ok();
    peer.is_some_and(|peer| peer.is_loopback())
}

/// A request to this PC, from this PC. Both sides count: anyone can write the host name.
fn is_local(call: &Call) -> bool {
    let host = call.asked.host_name();
    ["localhost", "127.0.0.1", "::1"].contains(&host.as_str()) && is_from_here(call)
}

/// Whether the token shows a person. Always, while the check is off.
pub async fn is_person(call: &Call, site: &SiteSettings, token: &str) -> Result<bool, ApiError> {
    if !site.turnstile_enabled {
        return Ok(true);
    }
    let key = keys(call, site).secret_key;
    if key.is_empty() && is_local(call) {
        tracing::warn!("Turnstile has no secret key: the check is left out for a local request");
        return Ok(true);
    }
    if key.is_empty() {
        tracing::error!("Turnstile is on but has no secret key for this host: nobody can sign up");
        return Err(ApiError::Refused(
            StatusCode::SERVICE_UNAVAILABLE,
            "Turnstile is enabled but has no secret key for this host",
        ));
    }
    let ip = call.app.client_ip(&call.asked);
    Ok(call.app.turnstile.accepts(token, &ip, &key).await)
}

/// The public key, while the check is on.
fn site_key(call: &Call) -> Result<String, ApiError> {
    let site = call.app.site();
    let key = keys(call, &site).site_key;
    if site.turnstile_enabled && !key.is_empty() {
        Ok(key)
    } else {
        Err(NO_CHECK)
    }
}

fn session_of(call: &Call) -> Result<String, ApiError> {
    let mut path = call.path();
    let session = path.required("session_id", &Text::any());
    path.finish()?;
    Ok(session)
}

/// `POST /auth/turnstile-session`.
pub async fn begin(call: Call) -> Answer {
    let site_key = site_key(&call)?;
    let session_id = BASE64URL_NOPAD.encode(&rand::random::<[u8; 24]>());
    let mut work = call.app.database.begin().await?;
    work.begin_widget(&session_id).await?;
    work.commit().await?;
    let session = Session {
        session_id,
        site_key,
    };
    json(StatusCode::OK, &session).map(not_kept)
}

/// `GET /auth/turnstile-widget/{session_id}`: the page.
pub async fn show(call: Call) -> Answer {
    let session = session_of(&call)?;
    let mut query = call.query();
    let theme = query.or("theme", &Text::any(), "dark".to_owned());
    let is_tab = query.or("standalone", &Flag, false);
    query.finish()?;
    let mut work = call.app.database.begin().await?;
    if work.widget_token(&session).await?.is_none() {
        let ended = "Session expired — reload the register page";
        return Err(ApiError::Refused(StatusCode::NOT_FOUND, ended));
    }
    let site_key = site_key(&call)?;
    let place = if is_tab { Place::Tab } else { Place::App };
    Ok(page(widget(place, (&site_key, &session), &theme)))
}

/// `POST /auth/turnstile-callback/{session_id}`: the page reports the token.
pub async fn report(call: Call) -> Answer {
    let session = session_of(&call)?;
    let mut query = call.query();
    let token = query.required("token", &Text::any().at_most(LONGEST_TOKEN));
    query.finish()?;
    let mut work = call.app.database.begin().await?;
    if !work.set_widget_token(&session, &token).await? {
        return Err(ApiError::Refused(StatusCode::NOT_FOUND, "Session expired"));
    }
    work.commit().await?;
    let told = plain(StatusCode::OK, "text/plain; charset=utf-8", "ok");
    Ok(not_kept(told))
}

/// `GET /auth/turnstile-token/{session_id}`: the app asks until the token is there. It is given
/// once.
pub async fn collect(call: Call) -> Answer {
    let session = session_of(&call)?;
    let mut work = call.app.database.begin().await?;
    let token = work.widget_token(&session).await?.flatten();
    let token = token.filter(|token| !token.is_empty());
    if token.is_some() {
        work.end_widget(&session).await?;
        work.commit().await?;
    }
    json(StatusCode::OK, &Reported { token }).map(not_kept)
}

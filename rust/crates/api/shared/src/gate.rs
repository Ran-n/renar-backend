/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.797426
+ Revised: 	2026/12/25 17:49:05.797426
*/

//! Cloudflare Access before the panel: one check for every path of it, so none can be missed.
//!
//! Without its two settings there is no check, as on a developer's PC. With them, a request that
//! didn't pass the policy gets the answer of a path that doesn't exist, and one that can't be
//! checked is refused too. Neither counts as an offence: a tab left open mustn't get the operator
//! banned.

use axum::http::StatusCode;
use axum::response::Response;
use chrono::Utc;
use renar_outside_access::Denied;

use crate::answer::{detail, not_found};
use crate::failure::Crashed;
use crate::headers::is_admin;
use crate::{App, Asked};

const TOKEN: &str = "cf-access-jwt-assertion";

impl App {
    /// The refusal of a request for the panel that didn't come through Access.
    pub(crate) async fn stopped_at_gate(&self, asked: &Asked) -> Result<Option<Response>, Crashed> {
        let admin = &self.settings.admin;
        let is_guarded = !admin.access_team_domain.is_empty() && !admin.access_aud.is_empty();
        if !is_guarded || !is_admin(self, &asked.path) {
            return Ok(None);
        }
        let token = asked.header(TOKEN).unwrap_or_default();
        let checked = self.gate.check(&token, &admin.access_aud, Utc::now()).await;
        let Err(denied) = checked else {
            return Ok(None);
        };
        let ip = self.client_ip(asked);
        match denied {
            Denied::Refused(reason) => {
                tracing::warn!("admin path refused for {ip}: Cloudflare Access token {reason}");
                Ok(Some(not_found()))
            }
            Denied::Unavailable(reason) => {
                tracing::error!(
                    "admin path refused for {ip}: Cloudflare Access keys unavailable: {reason}"
                );
                let status = StatusCode::SERVICE_UNAVAILABLE;
                Ok(Some(detail(status, "Admin access check unavailable")))
            }
            Denied::Broken(reason) => {
                tracing::error!("admin path refused for {ip}: Cloudflare Access: {reason}");
                Err(Crashed)
            }
        }
    }
}

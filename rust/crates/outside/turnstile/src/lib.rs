/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:22.943981
+ Revised: 	2026/12/25 15:41:05.494828
*/

//! Cloudflare Turnstile: whether whoever signs up is a person.

use std::time::Duration;

use renar_outside_http::{Client, Redirects};
use renar_platform_settings::Secret;
use serde_json::Value;

const ADDRESS: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
const WAIT: Duration = Duration::from_secs(10);

/// The service that checks tokens.
#[derive(Debug, Clone)]
pub struct Turnstile {
    client: Client,
    address: String,
}

impl Default for Turnstile {
    fn default() -> Self {
        Self::at(ADDRESS)
    }
}

impl Turnstile {
    /// The service at another address.
    #[must_use]
    pub fn at(address: &str) -> Self {
        Self {
            client: Client::new(WAIT, Redirects::Given),
            address: address.to_owned(),
        }
    }

    /// Whether the service accepts the token of a caller at `ip`. When it can't be asked the answer
    /// is no: an unchecked sign-up must never pass.
    pub async fn accepts(&self, token: &str, ip: &str, key: &Secret) -> bool {
        if token.is_empty() {
            return false;
        }
        let mut form = vec![("secret", key.expose()), ("response", token)];
        if !ip.is_empty() {
            form.push(("remoteip", ip));
        }
        let answer = match self.client.post_form(&self.address, &form).await {
            Ok(answer) if answer.is_ok() => answer,
            Ok(answer) => {
                tracing::warn!("Turnstile answered HTTP {}", answer.status);
                return false;
            }
            Err(error) => {
                tracing::warn!("Turnstile can't be reached: {error}");
                return false;
            }
        };
        let Some(Value::Object(result)) = answer.json() else {
            tracing::warn!("Turnstile answered something that isn't a JSON object");
            return false;
        };
        let is_accepted = result.get("success") == Some(&Value::Bool(true));
        if !is_accepted {
            let codes = result.get("error-codes");
            tracing::info!("Turnstile refuses a sign-up: {codes:?}");
        }
        is_accepted
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:49:05.614757
+ Revised: 	2026/12/25 17:49:05.614757
*/

//! Cloudflare Access: whether a request passed the policy that guards the admin panel.
//!
//! Access adds a signed token to each request it lets through. That a request comes from one of Cloudflare's
//! addresses proves nothing, because anyone can point a name of their own at the server through Cloudflare. The
//! signature, the audience and the issuer do.

mod keys;
mod token;

use chrono::{DateTime, Utc};

use keys::Keys;
use token::Token;

/// Why a request isn't let through.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Denied {
    /// It didn't come through this policy. The words are for the log only.
    #[error("{0}")]
    Refused(&'static str),
    /// The keys can't be fetched, so nothing can be checked.
    #[error("{0}")]
    Unavailable(String),
    /// What came instead of the keys has none in it.
    #[error("{0}")]
    Broken(&'static str),
}

/// One team's Access, with its keys.
pub struct Access {
    issuer: String,
    keys: Keys,
}

impl Access {
    /// The Access of a team, by its domain (`example.cloudflareaccess.com`).
    #[must_use]
    pub fn of_team(domain: &str) -> Self {
        Self::at(&format!("https://{domain}/cdn-cgi/access/certs"), domain)
    }

    /// The same with its keys at another address.
    #[must_use]
    pub fn at(address: &str, domain: &str) -> Self {
        Self {
            issuer: format!("https://{domain}"),
            keys: Keys::at(address),
        }
    }

    /// Checks the token of a request to the application called `audience`.
    ///
    /// # Errors
    ///
    /// When it isn't good, or can't be checked.
    pub async fn check(
        &self,
        token: &str,
        audience: &str,
        now: DateTime<Utc>,
    ) -> Result<(), Denied> {
        if token.is_empty() {
            return Err(Denied::Refused("missing"));
        }
        let token = Token::read(token).ok_or(Denied::Refused("malformed"))?;
        let key = self.keys.named(token.key_id()).await?;
        token
            .check(&key, (&self.issuer, audience), now)
            .map_err(Denied::Refused)
    }
}

/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.188745
+ Revised: 	2026/12/25 15:41:03.725111
*/

//! What the server reaches outside itself, and how much work a password hash is.
//!
//! The server's own program takes [`Outside::real`]. Another program (the contract server) puts
//! its own in its place in code; no setting can.

use std::sync::Arc;

use renar_model_auth::HashCost;
use renar_outside_mail::{Brevo, Mailer};
use renar_outside_turnstile::Turnstile;
use renar_platform_settings::Settings;

/// See the module.
pub struct Outside {
    /// Sends e-mail.
    pub mailer: Arc<dyn Mailer>,
    /// Checks that whoever signs up is a person.
    pub turnstile: Turnstile,
    /// The work of a new password hash.
    pub hash_cost: HashCost,
}

impl Outside {
    /// The real services, with the keys of the settings.
    #[must_use]
    pub fn real(settings: &Settings) -> Self {
        Self {
            mailer: Arc::new(Brevo::new(settings.brevo_api_key.clone())),
            turnstile: Turnstile::default(),
            hash_cost: HashCost::REAL,
        }
    }
}

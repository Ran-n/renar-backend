/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.358377
+ Revised: 	2026/12/25 14:35:51.358377
*/

//! The site's settings, kept in memory: a request never waits for them.

use std::sync::{Arc, PoisonError, RwLock};

use renar_model_guard::Limits;
use renar_platform_database::SiteSettings;
use renar_platform_settings::Seeds;

use crate::App;

/// The settings last read, or those the environment gives until the first time.
pub(crate) struct Site(RwLock<Arc<SiteSettings>>);

impl Site {
    pub(crate) fn new(seeds: &Seeds) -> Self {
        let number = |column: &str| {
            let found = seeds.numbers.iter().find(|(name, _)| *name == column);
            found
                .and_then(|(_, number)| i32::try_from(*number).ok())
                .unwrap_or(i32::MAX)
        };
        let limits = Limits {
            rate_limit_per_minute: number("rate_limit_per_minute"),
            flood_ban_per_minute: number("flood_ban_per_minute"),
            auth_rate_limit_per_minute: number("auth_rate_limit_per_minute"),
            register_per_hour_per_ip: number("register_per_hour_per_ip"),
            username_check_per_minute: number("username_check_per_minute"),
            login_backoff_threshold: number("login_backoff_threshold"),
            login_backoff_account_threshold: number("login_backoff_account_threshold"),
            login_backoff_minutes: number("login_backoff_minutes"),
            probe_ban_threshold: number("probe_ban_threshold"),
            probe_window_minutes: number("probe_window_minutes"),
            ban_minutes: number("ban_minutes"),
            strike_ban_threshold: number("strike_ban_threshold"),
        };
        Self(RwLock::new(Arc::new(SiteSettings {
            limits,
            trust_proxy_headers: seeds.trust_proxy_headers,
            exempt_ips: seeds.exempt_ips.clone(),
            email_confirmation_grace_days: number("email_confirmation_grace_days"),
            deletion_grace_days: 30,
        })))
    }

    pub(crate) fn set(&self, settings: SiteSettings) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(settings);
    }
}

impl App {
    /// The site's settings, a few seconds old at most.
    #[must_use]
    pub fn site(&self) -> Arc<SiteSettings> {
        Arc::clone(&self.site.0.read().unwrap_or_else(PoisonError::into_inner))
    }
}

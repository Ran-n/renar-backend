/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:56.090072
+ Revised: 	2026/12/28 04:43:55.078211
*/

//! What the settings an admin changes in the panel start from.

use renar_model_guard::typed_address;

use crate::Env;

/// The first values of the database's `site_settings` row, which owns them from then on.
#[derive(Debug, Clone)]
pub struct Seeds {
    /// Whether anyone may register.
    pub registration_open: bool,
    /// Whether signing up asks for the Turnstile check.
    pub turnstile_enabled: bool,
    /// Host names that get the development Turnstile keys.
    pub turnstile_dev_hostnames: Vec<String>,
    /// Whether a proxy's forwarded address is believed.
    pub trust_proxy_headers: bool,
    /// Addresses the guard leaves alone.
    pub exempt_ips: Vec<String>,
    /// Who the server's e-mail comes from.
    pub email_sender_address: String,
    /// The name beside that address.
    pub email_sender_name: String,
    /// The numbers, under their column names.
    pub numbers: Vec<(&'static str, i64)>,
}

/// Every seeded number: its column, whose upper-case form is the setting's name, and its default.
const NUMBERS: [(&str, i64); 16] = [
    ("confirmation_code_ttl_minutes", 15),
    ("email_confirmation_grace_days", 7),
    ("unconfirmed_account_cleanup_days", 14),
    ("tmdb_db_cache_hours", 24),
    ("rate_limit_per_minute", 600),
    ("flood_ban_per_minute", 2000),
    ("auth_rate_limit_per_minute", 30),
    ("register_per_hour_per_ip", 20),
    ("username_check_per_minute", 60),
    ("login_backoff_threshold", 5),
    ("login_backoff_account_threshold", 30),
    ("login_backoff_minutes", 15),
    ("probe_ban_threshold", 12),
    ("probe_window_minutes", 10),
    ("ban_minutes", 60),
    ("strike_ban_threshold", 5),
];

impl Seeds {
    pub(crate) fn read(env: &mut Env) -> Self {
        Self {
            registration_open: env.on_by_default("REGISTRATION_OPEN"),
            turnstile_enabled: env.on_by_default("TURNSTILE_ENABLED"),
            turnstile_dev_hostnames: env.list("TURNSTILE_DEV_HOSTNAMES", &[]),
            trust_proxy_headers: env.off_by_default("TRUST_PROXY_HEADERS"),
            exempt_ips: exempt_ips(env),
            email_sender_address: env.text("EMAIL_SENDER_ADDRESS", "noreply@renar.app"),
            email_sender_name: env.text("EMAIL_SENDER_NAME", "Renar"),
            numbers: NUMBERS
                .map(|(column, default)| (column, env.number(&column.to_uppercase(), default)))
                .to_vec(),
        }
    }
}

/// The addresses in the one form that callers' addresses are compared in, as the panel's form
/// writes them: one in another form would exempt nobody.
fn exempt_ips(env: &mut Env) -> Vec<String> {
    const NAME: &str = "EXEMPT_IPS";
    let given = env.list(NAME, &["127.0.0.1", "::1"]);
    let read: Option<Vec<String>> = given.iter().map(|given| typed_address(given)).collect();
    read.unwrap_or_else(|| {
        let wanted = "must hold IP addresses only, such as [\"203.0.113.7\", \"2001:db8::7\"]";
        env.refuse(NAME, wanted);
        Vec::new()
    })
}

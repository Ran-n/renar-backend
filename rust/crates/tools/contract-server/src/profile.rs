/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:24.473472
+ Revised: 	2026/12/25 15:46:28.248473
*/

//! The settings the contract is recorded with, those of `tests/contract/env.py`.
//!
//! They are all given here: neither the environment nor a `.env` file reaches this server.

use std::path::Path;

use renar_platform_settings::{Env, Refused, Secret, Settings};

/// The two ways the contract is recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Without the abuse guard.
    Main,
    /// With it, and nobody exempt.
    Guarded,
}

/// Made-up values that sign, open and seal nothing real; the cases send the two tokens.
const PINNED: [(&str, &str); 32] = [
    ("LOG_LEVEL", "INFO"),
    ("ACCESS_TOKEN_EXPIRE_MINUTES", "10080"),
    ("DB_STATEMENT_TIMEOUT_S", "30"),
    ("DB_IDLE_TRANSACTION_TIMEOUT_S", "600"),
    (
        "CORS_ORIGINS",
        r#"["http://localhost:8550", "http://127.0.0.1:8550"]"#,
    ),
    ("TMDB_API_KEY", "itest-fake-tmdb-key-0123456789"),
    ("TURNSTILE_DEV_HOSTNAMES", "[]"),
    ("EMAIL_SENDER_ADDRESS", "noreply@example.org"),
    ("EMAIL_SENDER_NAME", "Renar"),
    ("CONFIRMATION_CODE_TTL_MINUTES", "15"),
    ("EMAIL_CONFIRMATION_GRACE_DAYS", "7"),
    ("UNCONFIRMED_ACCOUNT_CLEANUP_DAYS", "14"),
    ("ADMIN_API_TOKEN", "contract-admin-api-token-0123456789"),
    ("ADMIN_PATH", "/admin"),
    (
        "INTERNAL_SERVICE_SECRET",
        "contract-internal-service-secret-0123456789",
    ),
    ("ENABLE_DOCS", "false"),
    ("REGISTRATION_OPEN", "true"),
    ("TURNSTILE_ENABLED", "false"),
    ("TRUST_PROXY_HEADERS", "false"),
    ("TMDB_DB_CACHE_HOURS", "24"),
    ("RATE_LIMIT_PER_MINUTE", "600"),
    ("FLOOD_BAN_PER_MINUTE", "2000"),
    ("AUTH_RATE_LIMIT_PER_MINUTE", "30"),
    ("REGISTER_PER_HOUR_PER_IP", "20"),
    ("USERNAME_CHECK_PER_MINUTE", "60"),
    ("LOGIN_BACKOFF_THRESHOLD", "5"),
    ("LOGIN_BACKOFF_ACCOUNT_THRESHOLD", "30"),
    ("LOGIN_BACKOFF_MINUTES", "15"),
    ("PROBE_BAN_THRESHOLD", "12"),
    ("PROBE_WINDOW_MINUTES", "10"),
    ("BAN_MINUTES", "60"),
    ("STRIKE_BAN_THRESHOLD", "5"),
];

impl Profile {
    /// The profile of this name.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "main" => Some(Self::Main),
            "guarded" => Some(Self::Guarded),
            _ => None,
        }
    }

    const fn own(self) -> [(&'static str, &'static str); 2] {
        match self {
            Self::Main => [
                ("ABUSE_GUARD_ENABLED", "false"),
                ("EXEMPT_IPS", r#"["127.0.0.1", "::1"]"#),
            ],
            Self::Guarded => [("ABUSE_GUARD_ENABLED", "true"), ("EXEMPT_IPS", "[]")],
        }
    }

    /// The settings of a server on this database, with its files in this folder.
    ///
    /// # Errors
    ///
    /// When one can't be used, which is a mistake in this file.
    pub fn settings(self, database: &Secret, folder: &Path) -> Result<Settings, Refused> {
        let given = PINNED.into_iter().chain(self.own());
        // It signs sessions that end with this server.
        let signing_key = "nothing real is signed ".repeat(3);
        let own = [
            ("DATABASE_URL", database.expose()),
            ("SECRET_KEY", signing_key.as_str()),
        ];
        let pairs = given
            .chain(own)
            .map(|(name, value)| (name.to_owned(), value.to_owned()));
        Settings::read(Env::of(pairs), folder)
    }
}

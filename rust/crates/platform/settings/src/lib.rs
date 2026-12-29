/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:55.931609
+ Revised: 	2026/12/29 17:07:28.188866
*/

//! The server's settings, read once from the environment: the names, defaults and refusals of the Python server.
//!
//! Only the environment counts: a `.env` file is the service manager's to load. Settings an admin can change while the
//! server runs live in the database (`renar-platform-database`); here are the values they start from ([`Seeds`]).

mod admin;
mod env;
mod secret;
mod seeds;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

pub use admin::{Admin, SealingKeyError};
pub use env::{Env, Problem, Refused};
pub use secret::Secret;
pub use seeds::Seeds;

/// The shortest `SECRET_KEY` the server starts with, in characters.
pub const MIN_SECRET_KEY_CHARS: usize = 32;
const PLACEHOLDER_SECRET_KEYS: [&str; 2] = ["dev-only-", "change-me"];

/// The lowest level that is logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    /// Everything.
    Debug,
    /// Completed operations and up.
    Info,
    /// Expected failures and up.
    Warning,
    /// Unexpected failures and up.
    Error,
    /// Only what stops the server.
    Critical,
}

/// What the server may take of the database: connections, and time in a request's transaction.
#[derive(Debug, Clone, Copy)]
pub struct DatabaseLimits {
    /// The most connections open at once.
    pub connections: u32,
    /// How long a request waits for a connection, a new one or another request's, in seconds.
    pub connect_s: u64,
    /// The longest one statement may run, in seconds.
    pub statement_s: i64,
    /// The longest a transaction may sit open without running anything, in seconds.
    pub idle_transaction_s: i64,
}

/// One pair of Cloudflare Turnstile keys.
#[derive(Debug, Clone)]
pub struct TurnstileKeys {
    /// The public key the sign-up page shows.
    pub site_key: String,
    /// The key the answer is checked with.
    pub secret_key: Secret,
}

/// Looking for episodes that got out before their air date. Without a proxy nothing is asked.
#[derive(Debug, Clone)]
pub struct LeakSettings {
    /// The proxy for it, as `socks5h://host:port`.
    pub proxy_url: Secret,
    /// The key of `OpenSubtitles`; none when it isn't to be asked.
    pub opensubtitles_api_key: Secret,
    /// Whether xREL is asked.
    pub xrel_enabled: bool,
}

/// Everything the environment decides.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The lowest level that is logged.
    pub log_level: LogLevel,
    /// Signs app tokens and the panel's cookies.
    pub secret_key: Secret,
    /// The database's address, password included.
    pub database_url: Secret,
    /// How long a sign-in lasts, in minutes.
    pub access_token_expire_minutes: i64,
    /// The most connections to the database, and its time limits on requests.
    pub database_limits: DatabaseLimits,
    /// Browser origins that may call the server.
    pub cors_origins: Vec<String>,
    /// The key of The Movie Database.
    pub tmdb_api_key: Secret,
    /// The key of `TheTVDB`.
    pub tvdb_api_key: Secret,
    /// The sign-up check's keys.
    pub turnstile: TurnstileKeys,
    /// Its keys for requests to a development host name.
    pub dev_turnstile: TurnstileKeys,
    /// Where leaked episodes are looked for.
    pub leaks: LeakSettings,
    /// The key of the e-mail service.
    pub brevo_api_key: Secret,
    /// Where pictures are kept.
    pub media_dir: PathBuf,
    /// The admin panel's settings.
    pub admin: Admin,
    /// Shared with the web app's own guard.
    pub internal_service_secret: Secret,
    /// Replaced by `update_feeds`; read only to warn about it.
    pub update_release_url: String,
    /// Where new releases are looked for.
    pub update_feeds: Vec<String>,
    /// The folder through which the server and its updater speak.
    pub update_dir: PathBuf,
    /// Where the server listens, and the updater asks whether it is well.
    pub listen: SocketAddr,
    /// The most callers connected at once.
    pub max_connections: u32,
    /// Whether requests are counted, throttled and banned at all.
    pub abuse_guard_enabled: bool,
    /// Whether the API's description is served.
    pub enable_docs: bool,
    /// What the database's own settings start from.
    pub seeds: Seeds,
}

impl Settings {
    /// Reads every setting. Relative folders are taken from `root`.
    ///
    /// # Errors
    ///
    /// Every name whose value can't be used, never the value itself.
    pub fn read(env: Env, root: &Path) -> Result<Self, Refused> {
        let mut env = env;
        let settings = Self {
            log_level: log_level(&mut env),
            secret_key: env.secret("SECRET_KEY", "dev-only-secret-change-me-in-production-0000"),
            database_url: env.required_secret("DATABASE_URL"),
            access_token_expire_minutes: env.number("ACCESS_TOKEN_EXPIRE_MINUTES", 60 * 24 * 7),
            database_limits: DatabaseLimits {
                connections: env.count("DB_MAX_CONNECTIONS", 15),
                connect_s: 5,
                statement_s: env.positive("DB_STATEMENT_TIMEOUT_S", 30),
                idle_transaction_s: env.positive("DB_IDLE_TRANSACTION_TIMEOUT_S", 600),
            },
            cors_origins: env.list(
                "CORS_ORIGINS",
                &["http://localhost:8550", "http://127.0.0.1:8550"],
            ),
            tmdb_api_key: env.secret("TMDB_API_KEY", ""),
            tvdb_api_key: env.secret("TVDB_API_KEY", ""),
            turnstile: turnstile(&mut env, "PROD"),
            dev_turnstile: turnstile(&mut env, "DEV"),
            leaks: leaks(&mut env),
            brevo_api_key: env.secret("BREVO_API_KEY", ""),
            media_dir: root.join(env.text("MEDIA_DIR", "./media")),
            admin: Admin::read(&mut env, root),
            internal_service_secret: env.secret("INTERNAL_SERVICE_SECRET", ""),
            update_release_url: env.text("UPDATE_RELEASE_URL", ""),
            update_feeds: update_feeds(&mut env),
            update_dir: root.join(env.text("UPDATE_DIR", "/var/lib/renar-update")),
            listen: listen(&mut env),
            max_connections: env.count("SERVER_MAX_CONNECTIONS", 2000),
            abuse_guard_enabled: env.on_by_default("ABUSE_GUARD_ENABLED"),
            enable_docs: env.off_by_default("ENABLE_DOCS"),
            seeds: Seeds::read(&mut env),
        };
        env.finish(settings)
    }

    /// Why the server must not sign anything with this `SECRET_KEY`, if it must not: a published placeholder or a short
    /// key would let anyone make a sign-in.
    #[must_use]
    pub fn forgeable_key(&self) -> Option<String> {
        let key = self.secret_key.expose();
        let placeholder = PLACEHOLDER_SECRET_KEYS
            .iter()
            .any(|start| key.starts_with(start));
        (placeholder || key.chars().count() < MIN_SECRET_KEY_CHARS).then(|| {
            format!(
                "SECRET_KEY must be a random string of at least {MIN_SECRET_KEY_CHARS} characters"
            )
        })
    }
}

/// Every interface unless told otherwise: phones on the same network reach the server too.
fn listen(env: &mut Env) -> SocketAddr {
    let everywhere = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let read = |text: &str| text.trim().parse().ok();
    let host = env.parsed("SERVER_HOST", everywhere, (read, "must be an IP address"));
    let read = |text: &str| text.trim().parse().ok().filter(|port| *port != 0);
    let port = env.parsed("SERVER_PORT", 8000, (read, "must be a port, 1 to 65535"));
    SocketAddr::new(host, port)
}

fn log_level(env: &mut Env) -> LogLevel {
    match env.text("LOG_LEVEL", "INFO").trim().to_uppercase().as_str() {
        "DEBUG" => LogLevel::Debug,
        "INFO" => LogLevel::Info,
        "WARNING" => LogLevel::Warning,
        "ERROR" => LogLevel::Error,
        "CRITICAL" => LogLevel::Critical,
        _ => {
            env.refuse(
                "LOG_LEVEL",
                "must be DEBUG, INFO, WARNING, ERROR or CRITICAL",
            );
            LogLevel::Info
        }
    }
}

fn turnstile(env: &mut Env, which: &str) -> TurnstileKeys {
    TurnstileKeys {
        site_key: env.text(&format!("{which}_TURNSTILE_SITE_KEY"), ""),
        secret_key: env.secret(&format!("{which}_TURNSTILE_SECRET_KEY"), ""),
    }
}

fn leaks(env: &mut Env) -> LeakSettings {
    let proxy_url = env.secret("LEAKS_PROXY_URL", "");
    if !proxy_url.is_empty() && !proxy_url.expose().starts_with("socks5h://") {
        env.refuse(
            "LEAKS_PROXY_URL",
            "must begin with socks5h://, so that the proxy resolves the names too",
        );
    }
    LeakSettings {
        proxy_url,
        opensubtitles_api_key: env.secret("OPENSUBTITLES_API_KEY", ""),
        xrel_enabled: env.off_by_default("XREL_ENABLED"),
    }
}

fn update_feeds(env: &mut Env) -> Vec<String> {
    let known = [
        "https://api.github.com/repos/Ran-n/renar-backend/releases/latest",
        "https://gitlab.com/api/v4/projects/Ran-n%2Frenar-backend/releases/permalink/latest",
    ];
    let feeds = env.list("UPDATE_FEEDS", &known);
    if feeds.is_empty() {
        env.refuse(
            "UPDATE_FEEDS",
            "is empty: name at least one forge's latest-release URL",
        );
    }
    feeds
}

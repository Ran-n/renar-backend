/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.665808
+ Revised: 	2026/12/25 14:35:54.665808
*/

//! The settings an admin changes while the server runs: the one row of `site_settings`.

use renar_model_guard::Limits;
use renar_platform_settings::Seeds;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{FromRow, Row};

use crate::{Database, Result};

/// The settings the ported routes and the guard read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteSettings {
    /// The guard's numbers.
    pub limits: Limits,
    /// Whether a proxy's word about the client's address is taken.
    pub trust_proxy_headers: bool,
    /// Addresses the guard leaves alone.
    pub exempt_ips: Vec<String>,
    /// Days a new account may sign in without confirming its address.
    pub email_confirmation_grace_days: i32,
    /// Days between asking for an account's deletion and the deletion.
    pub deletion_grace_days: i32,
}

impl FromRow<'_, PgRow> for SiteSettings {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        let limits = Limits {
            rate_limit_per_minute: row.try_get("rate_limit_per_minute")?,
            flood_ban_per_minute: row.try_get("flood_ban_per_minute")?,
            auth_rate_limit_per_minute: row.try_get("auth_rate_limit_per_minute")?,
            register_per_hour_per_ip: row.try_get("register_per_hour_per_ip")?,
            username_check_per_minute: row.try_get("username_check_per_minute")?,
            login_backoff_threshold: row.try_get("login_backoff_threshold")?,
            login_backoff_account_threshold: row.try_get("login_backoff_account_threshold")?,
            login_backoff_minutes: row.try_get("login_backoff_minutes")?,
            probe_ban_threshold: row.try_get("probe_ban_threshold")?,
            probe_window_minutes: row.try_get("probe_window_minutes")?,
            ban_minutes: row.try_get("ban_minutes")?,
            strike_ban_threshold: row.try_get("strike_ban_threshold")?,
        };
        Ok(Self {
            limits,
            trust_proxy_headers: row.try_get("trust_proxy_headers")?,
            exempt_ips: row.try_get::<Json<_>, _>("exempt_ips")?.0,
            email_confirmation_grace_days: row.try_get("email_confirmation_grace_days")?,
            deletion_grace_days: row.try_get("deletion_grace_days")?,
        })
    }
}

/// Switches that start on, whatever the environment says.
const SWITCHED_ON: [&str; 10] = [
    "email_confirmation_enabled",
    "premium_style_enabled",
    "premium_verification_enabled",
    "premium_background_enabled",
    "premium_themes_enabled",
    "premium_progress_style_enabled",
    "premium_episode_label_enabled",
    "premium_ranking_enabled",
    "premium_badge_progress_enabled",
    "premium_badge_showcase_enabled",
];

/// The first row, every column of it.
fn first_row(seeds: &Seeds) -> Value {
    let mut row = json!({
        "id": 1,
        "invite_only": false,
        "registration_open": seeds.registration_open,
        "turnstile_enabled": seeds.turnstile_enabled,
        "turnstile_dev_hostnames": seeds.turnstile_dev_hostnames,
        "trust_proxy_headers": seeds.trust_proxy_headers,
        "exempt_ips": seeds.exempt_ips,
        "email_sender_address": seeds.email_sender_address,
        "email_sender_name": seeds.email_sender_name,
        "username_cooldown_days": 30,
        "deletion_grace_days": 30,
    });
    for switch in SWITCHED_ON {
        row[switch] = Value::Bool(true);
    }
    for (column, number) in &seeds.numbers {
        row[*column] = json!(number);
    }
    row
}

impl Database {
    /// The site's settings; the first time, made from `seeds`.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn site_settings(&self, seeds: &Seeds) -> Result<SiteSettings> {
        const READ: &str = "SELECT * FROM site_settings WHERE id = 1";
        if let Some(settings) = sqlx::query_as(READ).fetch_optional(&self.pool).await? {
            return Ok(settings);
        }
        let make = "INSERT INTO site_settings
            SELECT (jsonb_populate_record(NULL::site_settings, $1)).* ON CONFLICT DO NOTHING";
        sqlx::query(make)
            .bind(Json(first_row(seeds)))
            .execute(&self.pool)
            .await?;
        Ok(sqlx::query_as(READ).fetch_one(&self.pool).await?)
    }
}

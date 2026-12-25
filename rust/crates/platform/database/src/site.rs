/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.665808
+ Revised: 	2026/12/25 15:41:02.234947
*/

//! The settings an admin changes while the server runs: the one row of `site_settings`.

use renar_model_guard::Limits;
use renar_platform_settings::Seeds;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::types::Json;

use crate::{Database, Result};

/// The settings, under the names of their columns.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the table's own columns"
)]
pub struct SiteSettings {
    /// The guard's numbers.
    #[serde(flatten)]
    pub limits: Limits,
    /// What a premium account gets.
    #[serde(flatten)]
    pub perks: Perks,
    /// Whether anyone may sign up.
    pub registration_open: bool,
    /// Whether signing up needs an invite.
    pub invite_only: bool,
    /// Whether signing up needs the Turnstile check.
    pub turnstile_enabled: bool,
    /// Host names that get the development Turnstile keys.
    pub turnstile_dev_hostnames: Vec<String>,
    /// Whether a proxy's word about the client's address is taken.
    pub trust_proxy_headers: bool,
    /// Addresses the guard leaves alone.
    pub exempt_ips: Vec<String>,
    /// Whether a new account must confirm its address.
    pub email_confirmation_enabled: bool,
    /// The address the server's e-mail comes from.
    pub email_sender_address: String,
    /// The name beside it.
    pub email_sender_name: String,
    /// Minutes an e-mailed code is good for.
    pub confirmation_code_ttl_minutes: i32,
    /// Days a new account may sign in without confirming its address.
    pub email_confirmation_grace_days: i32,
    /// Days until an account that never confirmed is deleted.
    pub unconfirmed_account_cleanup_days: i32,
    /// Days the name of a deleted account is held back.
    pub username_cooldown_days: i32,
    /// Days between asking for an account's deletion and the deletion.
    pub deletion_grace_days: i32,
    /// Hours a stored answer of TMDB is good for.
    pub tmdb_db_cache_hours: i32,
}

/// What a premium account gets, each with a switch for the whole site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the table's own columns"
)]
pub struct Perks {
    /// Colours of the name and of the ring round the picture.
    #[serde(rename = "premium_style_enabled")]
    pub style: bool,
    /// The verified mark.
    #[serde(rename = "premium_verification_enabled")]
    pub verification: bool,
    /// A banner.
    #[serde(rename = "premium_background_enabled")]
    pub background: bool,
    /// More themes.
    #[serde(rename = "premium_themes_enabled")]
    pub themes: bool,
    /// More ways to show progress.
    #[serde(rename = "premium_progress_style_enabled")]
    pub progress_style: bool,
    /// More ways to number an episode.
    #[serde(rename = "premium_episode_label_enabled")]
    pub episode_label: bool,
    /// The full ranking.
    #[serde(rename = "premium_ranking_enabled")]
    pub ranking: bool,
    /// How far each badge is.
    #[serde(rename = "premium_badge_progress_enabled")]
    pub badge_progress: bool,
    /// Badges on the profile.
    #[serde(rename = "premium_badge_showcase_enabled")]
    pub badge_showcase: bool,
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

impl SiteSettings {
    /// What the settings are before the database's row is read or made; `None` when a number of
    /// the environment is too large for its column.
    #[must_use]
    pub fn seeded(seeds: &Seeds) -> Option<Self> {
        serde_json::from_value(first_row(seeds)).ok()
    }
}

impl Database {
    /// The site's settings; the first time, made from `seeds`.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn site_settings(&self, seeds: &Seeds) -> Result<SiteSettings> {
        const READ: &str = "SELECT to_jsonb(site_settings) FROM site_settings WHERE id = 1";
        let row = sqlx::query_scalar(READ).fetch_optional(&self.pool).await?;
        if let Some(Json(settings)) = row {
            return Ok(settings);
        }
        let make = "INSERT INTO site_settings
            SELECT (jsonb_populate_record(NULL::site_settings, $1)).* ON CONFLICT DO NOTHING";
        sqlx::query(make)
            .bind(Json(first_row(seeds)))
            .execute(&self.pool)
            .await?;
        let Json(settings) = sqlx::query_scalar(READ).fetch_one(&self.pool).await?;
        Ok(settings)
    }
}

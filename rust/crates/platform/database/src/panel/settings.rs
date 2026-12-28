/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.153176
+ Revised: 	2026/12/28 09:32:43.326336
*/

//! Changing the site's settings, and what turning one off does.

use serde_json::{Map, Value};
use sqlx::types::Json;

use crate::{Result, Work};

/// The settings by the names of their columns.
pub type StoredSettings = Map<String, Value>;

impl Work {
    /// The stored settings, whose row is held until the transaction ends: two admins that save at
    /// once never lose one another's changes. Empty when there is no row.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn hold_settings(&mut self) -> Result<StoredSettings> {
        let read = "SELECT to_jsonb(site_settings) FROM site_settings WHERE id = 1 FOR UPDATE";
        let stored: Option<Json<StoredSettings>> = sqlx::query_scalar(read)
            .fetch_optional(&mut *self.0)
            .await?;
        Ok(stored.map(|Json(settings)| settings).unwrap_or_default())
    }

    /// Stores these settings; the others stay as they are.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn store_settings(&mut self, changed: StoredSettings) -> Result<()> {
        let store = "UPDATE site_settings SET (registration_open, invite_only, turnstile_enabled,
                turnstile_dev_hostnames, email_confirmation_enabled, rate_limit_per_minute,
                flood_ban_per_minute, auth_rate_limit_per_minute, register_per_hour_per_ip,
                username_check_per_minute, login_backoff_threshold,
                login_backoff_account_threshold, login_backoff_minutes, probe_ban_threshold,
                probe_window_minutes, ban_minutes, strike_ban_threshold, trust_proxy_headers,
                exempt_ips, tmdb_db_cache_hours, email_sender_name, email_sender_address,
                confirmation_code_ttl_minutes, email_confirmation_grace_days,
                unconfirmed_account_cleanup_days, username_cooldown_days, deletion_grace_days,
                premium_style_enabled, premium_verification_enabled, premium_background_enabled,
                premium_themes_enabled, premium_progress_style_enabled,
                premium_episode_label_enabled, premium_ranking_enabled,
                premium_badge_progress_enabled, premium_badge_showcase_enabled)
            = (SELECT registration_open, invite_only, turnstile_enabled,
                turnstile_dev_hostnames, email_confirmation_enabled, rate_limit_per_minute,
                flood_ban_per_minute, auth_rate_limit_per_minute, register_per_hour_per_ip,
                username_check_per_minute, login_backoff_threshold,
                login_backoff_account_threshold, login_backoff_minutes, probe_ban_threshold,
                probe_window_minutes, ban_minutes, strike_ban_threshold, trust_proxy_headers,
                exempt_ips, tmdb_db_cache_hours, email_sender_name, email_sender_address,
                confirmation_code_ttl_minutes, email_confirmation_grace_days,
                unconfirmed_account_cleanup_days, username_cooldown_days, deletion_grace_days,
                premium_style_enabled, premium_verification_enabled, premium_background_enabled,
                premium_themes_enabled, premium_progress_style_enabled,
                premium_episode_label_enabled, premium_ranking_enabled,
                premium_badge_progress_enabled, premium_badge_showcase_enabled
                FROM jsonb_populate_record(site_settings, $1))
            WHERE id = 1";
        let store = sqlx::query(store).bind(Json(changed));
        store.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Confirms every address that isn't yet, and gives how many: without the confirmation nobody
    /// is to be left waiting for it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn confirm_all_addresses(&mut self) -> Result<u64> {
        // Held first, by number, as everyone takes several accounts.
        let hold = "SELECT id FROM users WHERE NOT email_confirmed ORDER BY id FOR NO KEY UPDATE";
        let waiting: Vec<i32> = sqlx::query_scalar(hold).fetch_all(&mut *self.0).await?;
        let confirm = "UPDATE users SET email_confirmed = true, email_confirmation_bypassed = true
            WHERE id = ANY($1)";
        let confirm = sqlx::query(confirm).bind(waiting);
        let confirmed = confirm.execute(&mut *self.0).await?;
        Ok(confirmed.rows_affected())
    }
}

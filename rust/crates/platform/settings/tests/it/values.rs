/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:56.227821
+ Revised: 	2026/12/25 14:35:56.227821
*/

use renar_platform_settings::{LogLevel, Settings};
use serde_json::{Map, Value, json};

fn level(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warning => "WARNING",
        LogLevel::Error => "ERROR",
        LogLevel::Critical => "CRITICAL",
    }
}

fn admin(settings: &Settings) -> Value {
    let admin = &settings.admin;
    json!({
        "admin_api_token": admin.api_token.expose(),
        "admin_path": admin.path,
        "cf_access_team_domain": admin.access_team_domain,
        "cf_access_aud": admin.access_aud,
        "cf_access_phone_client_id": admin.access_phone_client_id.expose(),
        "cf_access_phone_client_secret": admin.access_phone_client_secret.expose(),
    })
}

fn services(settings: &Settings) -> Value {
    json!({
        "tmdb_api_key": settings.tmdb_api_key.expose(),
        "tvdb_api_key": settings.tvdb_api_key.expose(),
        "brevo_api_key": settings.brevo_api_key.expose(),
        "prod_turnstile_site_key": settings.turnstile.site_key,
        "prod_turnstile_secret_key": settings.turnstile.secret_key.expose(),
        "dev_turnstile_site_key": settings.dev_turnstile.site_key,
        "dev_turnstile_secret_key": settings.dev_turnstile.secret_key.expose(),
        "internal_service_secret": settings.internal_service_secret.expose(),
        "update_release_url": settings.update_release_url,
        "update_feeds": settings.update_feeds,
    })
}

fn core(settings: &Settings) -> Value {
    json!({
        "log_level": level(settings.log_level),
        "secret_key": settings.secret_key.expose(),
        "database_url": settings.database_url.expose(),
        "access_token_expire_minutes": settings.access_token_expire_minutes,
        "db_statement_timeout_s": settings.database_limits.statement_s,
        "db_idle_transaction_timeout_s": settings.database_limits.idle_transaction_s,
        "cors_origins": settings.cors_origins,
        "abuse_guard_enabled": settings.abuse_guard_enabled,
        "enable_docs": settings.enable_docs,
    })
}

fn seeds(settings: &Settings) -> Value {
    let seeds = &settings.seeds;
    let mut values = json!({
        "registration_open": seeds.registration_open,
        "turnstile_enabled": seeds.turnstile_enabled,
        "turnstile_dev_hostnames": seeds.turnstile_dev_hostnames,
        "trust_proxy_headers": seeds.trust_proxy_headers,
        "exempt_ips": seeds.exempt_ips,
        "email_sender_address": seeds.email_sender_address,
        "email_sender_name": seeds.email_sender_name,
    });
    for (column, number) in &seeds.numbers {
        values[*column] = json!(number);
    }
    values
}

/// Every setting under its Python name.
pub fn values(settings: &Settings) -> Map<String, Value> {
    let groups = [
        core(settings),
        services(settings),
        admin(settings),
        seeds(settings),
    ];
    groups
        .iter()
        .filter_map(Value::as_object)
        .flat_map(Clone::clone)
        .collect()
}

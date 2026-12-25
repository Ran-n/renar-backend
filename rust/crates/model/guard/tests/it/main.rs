/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.904279
+ Revised: 	2026/12/25 14:35:53.904279
*/

//! The guard's rules, with the time given instead of read.

mod budgets;
mod clients;
mod door;

use chrono::{DateTime, TimeDelta, Utc};
use renar_model_guard::Limits;

/// Small numbers, so a test needs few visits.
const LIMITS: Limits = Limits {
    rate_limit_per_minute: 3,
    flood_ban_per_minute: 5,
    auth_rate_limit_per_minute: 2,
    register_per_hour_per_ip: 1,
    username_check_per_minute: 2,
    login_backoff_threshold: 2,
    login_backoff_account_threshold: 3,
    login_backoff_minutes: 15,
    probe_ban_threshold: 3,
    probe_window_minutes: 10,
    ban_minutes: 60,
    strike_ban_threshold: 5,
};

/// So many seconds into the test.
fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::UNIX_EPOCH + TimeDelta::seconds(seconds)
}

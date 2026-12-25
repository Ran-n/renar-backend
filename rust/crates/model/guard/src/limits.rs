/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.478897
+ Revised: 	2026/12/25 15:41:01.859630
*/

//! The guard's numbers, which an admin can change while the server runs.

use chrono::TimeDelta;
use serde::Deserialize;

/// Every ceiling the guard keeps. The names are those of the `site_settings` columns.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Limits {
    /// Requests a minute from one address before it is told to wait.
    pub rate_limit_per_minute: i32,
    /// Requests a minute that earn a ban.
    pub flood_ban_per_minute: i32,
    /// Requests a minute to the routes that check a password or a code.
    pub auth_rate_limit_per_minute: i32,
    /// Accounts one address may ask for in an hour.
    pub register_per_hour_per_ip: i32,
    /// Checks a minute of whether a username is free.
    pub username_check_per_minute: i32,
    /// Wrong passwords for one name from one address.
    pub login_backoff_threshold: i32,
    /// Wrong passwords for one name from anywhere.
    pub login_backoff_account_threshold: i32,
    /// How long a wrong password counts.
    pub login_backoff_minutes: i32,
    /// Unknown paths that earn a ban.
    pub probe_ban_threshold: i32,
    /// How long an unknown path counts.
    pub probe_window_minutes: i32,
    /// The first ban's length; each further one is twice as long.
    pub ban_minutes: i32,
    /// The offence that turns into a ban for good.
    pub strike_ban_threshold: i32,
}

impl Limits {
    /// How long a wrong password counts.
    pub(crate) fn login_window(&self) -> TimeDelta {
        TimeDelta::minutes(self.login_backoff_minutes.into())
    }

    /// How long an unknown path counts.
    pub(crate) fn probe_window(&self) -> TimeDelta {
        TimeDelta::minutes(self.probe_window_minutes.into())
    }
}

/// Whether `count` things are more than `limit`, a number an admin typed.
pub(crate) fn over(count: usize, limit: i32) -> bool {
    usize::try_from(limit).map_or(true, |limit| count > limit)
}

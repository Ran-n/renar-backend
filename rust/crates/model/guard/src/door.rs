/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:53.334446
+ Revised: 	2026/12/28 04:43:53.838349
*/

//! Who is let in: the bans in force and the hits of every address, each under its
//! [`network_of`].

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};

use crate::Limits;
use crate::limits::over;
use crate::network::network_of;
use crate::window::{Windows, wait_s};

const MINUTE: TimeDelta = TimeDelta::minutes(1);
const HOUR: TimeDelta = TimeDelta::hours(1);
/// What a throttled client is told to wait, in seconds.
const THROTTLE_WAIT_S: i64 = 60;

/// Health checks and the browser's own errands never use up anyone's budget.
const UNCOUNTED: [&str; 3] = ["/health", "/robots.txt", "/favicon.ico"];
/// Every request here is a guess at a password or a code, or has a code mailed, and costs a slow
/// hash.
const AUTH: [&str; 15] = [
    "/auth/login",
    "/auth/login/code",
    "/auth/authenticator/begin",
    "/auth/authenticator/confirm",
    "/auth/authenticator/recovery-codes",
    "/auth/authenticator/disable",
    "/auth/register",
    "/auth/confirm-email",
    "/auth/confirm-email-session",
    "/auth/resend-confirmation",
    "/auth/resend-confirmation-session",
    "/auth/change-unconfirmed-email",
    "/auth/change-unconfirmed-email-session",
    "/auth/change_password",
    "/auth/account-deletion",
];
const REGISTER: &str = "/auth/register";
const USERNAME_CHECK: &str = "/auth/username-available";

/// One request at the door.
#[derive(Debug, Clone, Copy)]
pub struct Visit<'a> {
    /// Who asks.
    pub ip: &'a str,
    /// Whether it is a `POST`.
    pub is_post: bool,
    /// What for, percent-decoded.
    pub path: &'a str,
}

/// How a banned address is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Barred {
    /// Banned for good.
    ForGood,
    /// Banned for so many more seconds.
    For(i64),
}

/// What the counts say of a visit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// It may go on.
    In,
    /// It must wait so many seconds.
    Wait(i64),
    /// It must wait, and its address earns a ban.
    Flood,
    /// It must wait so many seconds, and this is the first of a burst of username checks.
    UsernameBurst(i64),
}

#[derive(Default)]
struct State {
    banned: HashSet<String>,
    banned_until: HashMap<String, DateTime<Utc>>,
    being_banned: HashSet<String>,
    hits: Windows<String>,
    auth: Windows<String>,
    registrations: Windows<String>,
    username_checks: Windows<String>,
    probes: Windows<String>,
}

impl State {
    fn count_registration(&mut self, ip: String, limits: &Limits, now: DateTime<Utc>) -> Pass {
        let hits = self.registrations.note(ip, HOUR, now);
        let refused = over(hits.len(), limits.register_per_hour_per_ip);
        if refused {
            Pass::Wait(wait_s(hits[0], HOUR, now))
        } else {
            Pass::In
        }
    }

    /// Typing a name on the sign-up form never uses up the attempts its button needs.
    fn count_username_check(&mut self, ip: String, limits: &Limits, now: DateTime<Utc>) -> Pass {
        let hits = self.username_checks.note(ip, MINUTE, now);
        let limit = limits.username_check_per_minute;
        if !over(hits.len(), limit) {
            return Pass::In;
        }
        let wait = wait_s(hits[0], MINUTE, now);
        if over(hits.len() - 1, limit) {
            Pass::Wait(wait)
        } else {
            Pass::UsernameBurst(wait)
        }
    }
}

/// The guard's memory.
#[derive(Default)]
pub struct Door(Mutex<State>);

/// The right to ban an address, held by one of the requests that earned it: the others of the
/// same flood must not count as further offences.
pub struct Banning<'a> {
    door: &'a Door,
    ip: String,
}

impl Drop for Banning<'_> {
    fn drop(&mut self) {
        self.door.state().being_banned.remove(&self.ip);
    }
}

impl Door {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Bans addresses for good.
    pub fn ban(&self, ips: impl IntoIterator<Item = String>) {
        let ips = ips.into_iter().map(|ip| network_of(&ip));
        self.state().banned.extend(ips);
    }

    /// Lifts an address's ban for good. One for a while stays until it ends.
    pub fn pardon(&self, ip: &str) {
        self.state().banned.remove(&network_of(ip));
    }

    /// Bans an address until a moment, or longer if it already was.
    pub fn ban_until(&self, ip: &str, until: DateTime<Utc>) {
        let mut state = self.state();
        let end = state.banned_until.entry(network_of(ip)).or_insert(until);
        *end = until.max(*end);
    }

    /// How the address is banned at the moment, if it is.
    pub fn barred(&self, ip: &str, now: DateTime<Utc>) -> Option<Barred> {
        let ip = &network_of(ip);
        let mut state = self.state();
        if state.banned.contains(ip) {
            return Some(Barred::ForGood);
        }
        let until = *state.banned_until.get(ip)?;
        if now < until {
            return Some(Barred::For((until - now).num_seconds() + 1));
        }
        state.banned_until.remove(ip);
        None
    }

    /// Takes on the banning of an address; `None` when it is banned or being banned already.
    pub fn start_banning(&self, ip: &str) -> Option<Banning<'_>> {
        let ip = network_of(ip);
        let mut state = self.state();
        let banned = state.banned.contains(&ip) || state.banned_until.contains_key(&ip);
        let first = !banned && state.being_banned.insert(ip.clone());
        first.then(|| Banning { door: self, ip })
    }

    /// Counts a visit and says whether it may go on.
    pub fn count(&self, visit: Visit<'_>, limits: &Limits, now: DateTime<Utc>) -> Pass {
        let network = network_of(visit.ip);
        let ip = || network.clone();
        let mut state = self.state();
        if !UNCOUNTED.contains(&visit.path) {
            let hits = state.hits.note(ip(), MINUTE, now).len();
            if over(hits, limits.flood_ban_per_minute) {
                return Pass::Flood;
            }
            if over(hits, limits.rate_limit_per_minute) {
                return Pass::Wait(THROTTLE_WAIT_S);
            }
        }
        if AUTH.contains(&visit.path)
            && over(
                state.auth.note(ip(), MINUTE, now).len(),
                limits.auth_rate_limit_per_minute,
            )
        {
            return Pass::Wait(THROTTLE_WAIT_S);
        }
        match visit.path {
            REGISTER if visit.is_post => state.count_registration(ip(), limits, now),
            USERNAME_CHECK => state.count_username_check(ip(), limits, now),
            _ => Pass::In,
        }
    }

    /// Counts another way to learn whether a username is free, in the budget of the sign-up's check.
    pub fn count_name_look(&self, ip: &str, limits: &Limits, now: DateTime<Utc>) -> Pass {
        let ip = network_of(ip);
        self.state().count_username_check(ip, limits, now)
    }

    /// Counts a request for a path no route has; how many there were, once that earns a ban.
    pub fn count_probe(&self, ip: &str, limits: &Limits, now: DateTime<Utc>) -> Option<usize> {
        let probes = self
            .state()
            .probes
            .note(network_of(ip), limits.probe_window(), now)
            .len();
        over(probes + 1, limits.probe_ban_threshold).then_some(probes)
    }

    /// Forgets the bans that ended, and what no longer counts once there is much of it.
    pub fn sweep(&self, limits: &Limits, now: DateTime<Utc>) {
        let mut state = self.state();
        state.hits.sweep(MINUTE, now);
        state.auth.sweep(MINUTE, now);
        state.username_checks.sweep(MINUTE, now);
        state.registrations.sweep(HOUR, now);
        state.probes.sweep(limits.probe_window(), now);
        state.banned_until.retain(|_, until| *until >= now);
    }
}

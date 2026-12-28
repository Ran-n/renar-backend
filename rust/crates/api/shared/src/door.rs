/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.269511
+ Revised: 	2026/12/28 04:43:51.770848
*/

//! The guard at work: turns away banned and hurried addresses, and bans those that ask for it.
//! The rules are in `renar-model-guard`.

use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, TimeDelta, Utc};
use renar_model_guard::{Barred, Limits, Pass, ROBOTS_TXT, Visit, is_honeypot};
use renar_platform_database::{Failure, Strike};

use crate::answer::{TOO_MANY, detail, not_found, plain, too_many};
use crate::{ApiError, App, Asked};

fn note_name_burst(ip: &str, limits: &Limits) {
    let most = limits.username_check_per_minute;
    tracing::warn!("username checks from {ip} over {most} a minute");
}

impl App {
    /// The answer to a request that isn't let in.
    pub(crate) async fn turned_away(&self, asked: &Asked, ip: &str) -> Option<Response> {
        self.load_bans().await;
        let now = Utc::now();
        match self.door.barred(ip, now) {
            Some(Barred::ForGood) => return Some(detail(StatusCode::FORBIDDEN, "Forbidden")),
            Some(Barred::For(seconds)) => return Some(too_many(seconds)),
            None => {}
        }
        if asked.path == "/robots.txt" {
            return Some(plain(
                StatusCode::OK,
                "text/plain; charset=utf-8",
                ROBOTS_TXT,
            ));
        }
        if is_honeypot(&asked.path, self.settings.admin.root()) {
            self.spring(asked, ip).await;
            return Some(not_found());
        }
        self.throttled(asked, ip, now).await
    }

    /// The bans of before a restart, read once. A failure is tried again at the next request.
    async fn load_bans(&self) {
        let load = || async {
            let now = Utc::now();
            let bans = self.database.banned_ips().await?;
            let temporary = self.database.temporary_bans(now).await?;
            self.door.ban(bans);
            for (ip, until) in temporary {
                self.door.ban_until(&ip, until);
            }
            Ok::<_, Failure>(())
        };
        if let Err(failure) = self.bans_loaded.get_or_try_init(load).await {
            self.database.heal(&failure);
            tracing::error!("the bans can't be read, trying again at the next request: {failure}");
        }
    }

    /// Bans who asked for bait, unless another site's page made their browser do it.
    async fn spring(&self, asked: &Asked, ip: &str) {
        let site = asked.header("sec-fetch-site").unwrap_or_default();
        let path = &asked.path;
        if site.eq_ignore_ascii_case("cross-site") {
            tracing::info!("bait asked for by another site's page, {ip} not banned: {path}");
        } else {
            self.ban_for_good(ip, &format!("honeypot hit: {path}"))
                .await;
        }
    }

    async fn throttled(&self, asked: &Asked, ip: &str, now: DateTime<Utc>) -> Option<Response> {
        let site = self.site();
        let visit = Visit {
            ip,
            is_post: asked.method == Method::POST,
            path: &asked.path,
        };
        match self.door.count(visit, &site.limits, now) {
            Pass::In => None,
            Pass::Wait(seconds) => Some(too_many(seconds)),
            Pass::Flood => {
                let most = site.limits.flood_ban_per_minute;
                self.punish(ip, &format!("flood: >{most} req/min")).await;
                Some(too_many(60))
            }
            Pass::UsernameBurst(seconds) => {
                note_name_burst(ip, &site.limits);
                Some(too_many(seconds))
            }
        }
    }

    /// Counts a request that tells whether a username is free, as the sign-up's check of one is
    /// counted.
    ///
    /// # Errors
    ///
    /// When its address had as many answers as it may.
    pub fn count_name_look(&self, asked: &Asked) -> Result<(), ApiError> {
        let (ip, site) = (self.client_ip(asked), self.site());
        if !self.settings.abuse_guard_enabled || site.exempt_ips.contains(&ip) {
            return Ok(());
        }
        match self.door.count_name_look(&ip, &site.limits, Utc::now()) {
            Pass::Wait(seconds) => Err(ApiError::Throttled(TOO_MANY, seconds)),
            Pass::UsernameBurst(seconds) => {
                note_name_burst(&ip, &site.limits);
                Err(ApiError::Throttled(TOO_MANY, seconds))
            }
            Pass::In | Pass::Flood => Ok(()),
        }
    }

    /// Counts a request for a path that isn't there, and bans who walks through many.
    pub(crate) async fn note_probe(&self, asked: &Asked, ip: &str) {
        let site = self.site();
        if let Some(probes) = self.door.count_probe(ip, &site.limits, Utc::now()) {
            let (minutes, path) = (site.limits.probe_window_minutes, &asked.path);
            let reason = format!("probing: {probes} unknown paths in {minutes} min (last: {path})");
            self.punish(ip, &reason).await;
        }
    }

    /// Bans who earned it, unless another request of theirs is at it already. It is done whole
    /// even when they hang up.
    pub async fn punish(&self, ip: &str, reason: &str) {
        let (app, ip, reason) = (self.clone(), ip.to_owned(), reason.to_owned());
        let punish = async move {
            let Some(_banning) = app.door.start_banning(&ip) else {
                return;
            };
            let punished = app.strike(&ip, &reason).await;
            app.note_unstored(&ip, punished.map(drop));
        };
        self.to_the_end(punish).await;
    }

    /// Counts a wrong sign-in to the panel as an offence, unless the address is exempt.
    pub async fn note_panel_offence(&self, ip: &str) {
        if !self.site().exempt_ips.iter().any(|exempt| exempt == ip) {
            let punished = self.offence(ip, "admin login failed").await;
            self.note_unstored(ip, punished.map(drop));
        }
    }

    /// Counts an offence and bans the address: for a while, or for good after enough of them.
    /// Once begun it is done, whatever becomes of the caller.
    ///
    /// # Errors
    ///
    /// When a ban for good can't be stored. It holds until a restart all the same.
    pub async fn offence(&self, ip: &str, reason: &str) -> Result<Strike, Failure> {
        let (app, ip, reason) = (self.clone(), ip.to_owned(), reason.to_owned());
        self.to_the_end(async move { app.strike(&ip, &reason).await })
            .await
    }

    async fn strike(&self, ip: &str, reason: &str) -> Result<Strike, Failure> {
        let limits = &self.site().limits;
        let struck = self.database.strike(ip, reason, limits).await;
        let strike = struck.unwrap_or_else(|failure| {
            self.database.heal(&failure);
            tracing::error!("an offence of {ip} can't be stored, banning it once: {failure}");
            let ban = TimeDelta::minutes(limits.ban_minutes.into());
            Strike {
                count: 1,
                until: Some(Utc::now() + ban),
            }
        });
        let count = strike.count;
        if let Some(until) = strike.until {
            self.door.ban_until(ip, until);
            tracing::warn!("BANNED {ip} until {until} (offence #{count}): {reason}");
        } else {
            self.ban_address(ip, &format!("{count} repeated offenses: {reason}"))
                .await?;
        }
        Ok(strike)
    }

    /// Bans an address for good: at once, and then stored, whatever becomes of the caller.
    ///
    /// # Errors
    ///
    /// When it can't be stored. It holds until a restart all the same.
    pub async fn ban_address(&self, ip: &str, reason: &str) -> Result<(), Failure> {
        self.door.ban([ip.to_owned()]);
        let (app, ip, reason) = (self.clone(), ip.to_owned(), reason.to_owned());
        let store = async move {
            app.database.ban_ip(&ip, &reason).await?;
            tracing::warn!("PERMABANNED {ip}: {reason}");
            Ok(())
        };
        self.to_the_end(store).await
    }

    /// Lifts the ban for good that this server remembers of an address. The stored one is the
    /// caller's.
    pub fn pardon(&self, ip: &str) {
        self.door.pardon(ip);
    }

    async fn ban_for_good(&self, ip: &str, reason: &str) {
        let banned = self.ban_address(ip, reason).await;
        self.note_unstored(ip, banned);
    }

    fn note_unstored(&self, ip: &str, banned: Result<(), Failure>) {
        if let Err(failure) = banned {
            self.database.heal(&failure);
            tracing::error!("the ban of {ip} can't be stored, it lasts until a restart: {failure}");
        }
    }
}

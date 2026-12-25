/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.269511
+ Revised: 	2026/12/25 18:17:06.315563
*/

//! The guard at work: turns away banned and hurried addresses, and bans those that ask for it.
//! The rules are in `renar-model-guard`.

use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, TimeDelta, Utc};
use renar_model_guard::{Barred, Pass, ROBOTS_TXT, Visit, is_honeypot};
use renar_platform_database::{Failure, Strike};

use crate::answer::{detail, not_found, plain, too_many};
use crate::{App, Asked};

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
                let most = site.limits.username_check_per_minute;
                tracing::warn!("username checks from {ip} over {most} a minute");
                Some(too_many(seconds))
            }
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

    /// Counts an offence and bans the address: for a while, or for good after enough of them.
    async fn punish(&self, ip: &str, reason: &str) {
        let Some(_banning) = self.door.start_banning(ip) else {
            return;
        };
        self.strike(ip, reason).await;
    }

    /// Counts a wrong sign-in to the panel as an offence, unless the address is exempt.
    pub async fn note_panel_offence(&self, ip: &str) {
        if !self.site().exempt_ips.iter().any(|exempt| exempt == ip) {
            self.strike(ip, "admin login failed").await;
        }
    }

    async fn strike(&self, ip: &str, reason: &str) {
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
            self.ban_for_good(ip, &format!("{count} repeated offenses: {reason}"))
                .await;
        }
    }

    async fn ban_for_good(&self, ip: &str, reason: &str) {
        self.door.ban([ip.to_owned()]);
        match self.database.ban_ip(ip, reason).await {
            Ok(()) => tracing::warn!("PERMABANNED {ip}: {reason}"),
            Err(failure) => {
                self.database.heal(&failure);
                tracing::error!(
                    "the ban of {ip} can't be stored, it lasts until a restart: {failure}"
                );
            }
        }
    }
}

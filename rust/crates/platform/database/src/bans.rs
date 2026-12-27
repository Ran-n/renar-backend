/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.288142
+ Revised: 	2026/12/27 23:59:22.909281
*/

//! Bans, stored so a restart forgets none.
//!
//! A ban for good keeps the address it was given for, as an operator and the website know it, and
//! holds for its whole network (`network_of`). Offences are counted, so they are stored by network.

use chrono::{DateTime, TimeDelta, Utc};
use renar_model_guard::{Limits, canonical, network_of};

use crate::{Database, Result, Work};

/// The width of the columns that hold a reason.
const REASON_CHARS: usize = 255;
/// The longest temporary ban, in minutes.
const LONGEST_BAN: i64 = 24 * 60;

/// The addresses banned for good that may be of the network `$1`: that one, and every IPv6 one, which
/// only a colon tells. Older versions stored an IPv4 one as an IPv6 one if it was given so.
const BANNED: &str = "SELECT ip FROM banned_ips WHERE ip = $1 OR ip LIKE '%:%'";
/// The same of those with offences. Older versions counted them by address.
const STRUCK: &str = "SELECT ip FROM strikes WHERE ip = $1 OR ip LIKE '%:%'";

/// What an offence led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strike {
    /// The address's offences in a row.
    pub count: i32,
    /// Until when it is banned; `None` when it is to be banned for good.
    pub until: Option<DateTime<Utc>>,
}

/// A reason that fits its column. It can quote the path of a request, and one the database
/// refuses would keep the ban itself from being stored.
fn storable(reason: &str) -> String {
    reason
        .chars()
        .filter(|char| *char != '\0')
        .take(REASON_CHARS)
        .collect()
}

/// How long the offence number `count` is banned: twice as long each time, a day at most.
fn ban_length(count: i32, limits: &Limits) -> TimeDelta {
    let doublings = u32::try_from(count - 1).unwrap_or_default().min(20);
    let minutes = i64::from(limits.ban_minutes).saturating_mul(1 << doublings);
    TimeDelta::minutes(minutes.min(LONGEST_BAN))
}

impl Work {
    /// The addresses that `find` lists of the network of `ip`, as they are written.
    async fn like(&mut self, find: &'static str, ip: &str) -> Result<Vec<String>> {
        let network = network_of(ip);
        let find = sqlx::query_scalar(find).bind(&network);
        let found: Vec<String> = find.fetch_all(&mut *self.0).await?;
        let holds = |stored: &String| network_of(stored) == network;
        Ok(found.into_iter().filter(holds).collect())
    }

    /// Lifts every ban of an address and of its network, and forgets its offences: with them, the
    /// next one would ban it for good again at once. How many bans and how many counts of offences
    /// there were.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unban_address(&mut self, ip: &str) -> Result<(u64, u64)> {
        let bans = self.like(BANNED, ip).await?;
        let lift = sqlx::query("DELETE FROM banned_ips WHERE ip = ANY($1)").bind(bans);
        let bans = lift.execute(&mut *self.0).await?.rows_affected();
        let strikes = self.like(STRUCK, ip).await?;
        let forget = sqlx::query("DELETE FROM strikes WHERE ip = ANY($1)").bind(strikes);
        let strikes = forget.execute(&mut *self.0).await?.rows_affected();
        Ok((bans, strikes))
    }
}

impl Database {
    /// The addresses banned for good.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn banned_ips(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT ip FROM banned_ips")
            .fetch_all(&self.pool)
            .await?)
    }

    /// The addresses banned for a while, and until when.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn temporary_bans(&self, now: DateTime<Utc>) -> Result<Vec<(String, DateTime<Utc>)>> {
        let bans = "SELECT ip, banned_until FROM strikes WHERE banned_until > $1";
        Ok(sqlx::query_as(bans).bind(now).fetch_all(&self.pool).await?)
    }

    /// Stores a ban for good, unless there is one of the same network.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn ban_ip(&self, ip: &str, reason: &str) -> Result<()> {
        if !self.begin().await?.like(BANNED, ip).await?.is_empty() {
            return Ok(());
        }
        let ban = "INSERT INTO banned_ips (ip, reason, created_at) VALUES ($1, $2, $3)
            ON CONFLICT (ip) DO NOTHING";
        let ban = sqlx::query(ban)
            .bind(canonical(ip))
            .bind(storable(reason))
            .bind(Utc::now());
        ban.execute(&self.pool).await?;
        Ok(())
    }

    /// Counts an offence. A day without one forgives the earlier ones; enough in a row end in a
    /// ban for good, which the caller stores.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn strike(&self, ip: &str, reason: &str, limits: &Limits) -> Result<Strike> {
        let (ip, now) = (network_of(ip), Utc::now());
        let offend =
            "INSERT INTO strikes (ip, count, reason, last_offense_at) VALUES ($1, 1, $2, $3)
            ON CONFLICT (ip) DO UPDATE SET reason = $2, last_offense_at = $3, count =
                CASE WHEN $3 - strikes.last_offense_at > interval '24 hours' THEN 1
                ELSE strikes.count + 1 END
            RETURNING count";
        let mut work = self.begin_chore().await?;
        let offend = sqlx::query_scalar(offend)
            .bind(&ip)
            .bind(storable(reason))
            .bind(now);
        let count: i32 = offend.fetch_one(&mut *work).await?;
        let until = (count < limits.strike_ban_threshold).then(|| now + ban_length(count, limits));
        let ban = "UPDATE strikes SET banned_until = $2 WHERE ip = $1";
        sqlx::query(ban)
            .bind(&ip)
            .bind(until)
            .execute(&mut *work)
            .await?;
        work.commit().await?;
        Ok(Strike { count, until })
    }

    /// Forgets the offences older than `since`; how many there were.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn forget_strikes(&self, since: DateTime<Utc>) -> Result<u64> {
        let forget = "DELETE FROM strikes WHERE last_offense_at < $1";
        Ok(sqlx::query(forget)
            .bind(since)
            .execute(&self.pool)
            .await?
            .rows_affected())
    }
}

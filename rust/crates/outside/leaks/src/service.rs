/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:21:41.881388
+ Revised: 	2026/12/29 19:45:27.249260
*/

//! One of the services: a request at a time with a pause between two, and a longer rest when it asks for
//! one or doesn't work.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use renar_outside_http::{Client, Extras};
use serde_json::Value;
use tokio::time::Instant;

/// How long it is left alone when it says that it had too many requests but not until when.
const TOO_MANY: Duration = Duration::from_hours(1);
/// The bounds of what it may ask for.
const SHORTEST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_hours(24);
/// How long when it, or the proxy, doesn't work or refuses who asks.
const BROKEN: Duration = Duration::from_mins(15);

type Asked<'a> = (&'a [(&'a str, &'a str)], &'a [(&'static str, &'a str)]);

pub struct Service {
    client: Client,
    name: &'static str,
    base: String,
    gap: Duration,
    /// When it was last asked. Whoever holds it has their turn.
    last: tokio::sync::Mutex<Option<Instant>>,
    rests_until: Mutex<Option<Instant>>,
}

/// How long to leave it alone after a status, if at all.
fn rest_after(status: u16, asked: Option<&str>) -> Option<Duration> {
    let asked = asked.and_then(|text| text.trim().parse().ok());
    let asked = asked.map(|seconds| Duration::from_secs(seconds).clamp(SHORTEST, LONGEST));
    match status {
        429 => Some(asked.unwrap_or(TOO_MANY)),
        401 | 403 | 500.. => Some(asked.unwrap_or(BROKEN)),
        _ => None,
    }
}

impl Service {
    pub fn new(client: Client, (name, base): (&'static str, &str), gap: Duration) -> Self {
        Self {
            client,
            name,
            base: base.to_owned(),
            gap,
            last: tokio::sync::Mutex::default(),
            rests_until: Mutex::default(),
        }
    }

    pub fn is_resting(&self) -> bool {
        let until = self.rests_until.lock();
        let until = until.unwrap_or_else(PoisonError::into_inner);
        until.is_some_and(|until| until > Instant::now())
    }

    fn rest(&self, length: Duration) {
        tracing::warn!("{} is left alone for {} s", self.name, length.as_secs());
        let mut until = self
            .rests_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *until = Some(Instant::now() + length);
    }

    /// What it answers at a path, in JSON. None while it rests and when it gives nothing, which is logged
    /// without what was asked for.
    pub async fn get(&self, path: &str, (query, headers): Asked<'_>) -> Option<Value> {
        let mut last = self.last.lock().await;
        if self.is_resting() {
            return None;
        }
        if let Some(last) = *last {
            tokio::time::sleep_until(last + self.gap).await;
        }
        let address = format!("{}{path}", self.base);
        let reply = self.client.get(&address, Extras { query, headers }).await;
        *last = Some(Instant::now());
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                tracing::warn!("{} can't be reached: {error}", self.name);
                self.rest(BROKEN);
                return None;
            }
        };
        if let Some(length) = rest_after(reply.status, reply.retry_after.as_deref()) {
            tracing::warn!("{} answered HTTP {}", self.name, reply.status);
            self.rest(length);
            return None;
        }
        let answer = reply.json().filter(|_| reply.is_ok());
        if answer.is_none() {
            let status = reply.status;
            tracing::warn!("{} gave no answer of use: HTTP {status}", self.name);
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rests_as_long_as_it_asks_for_within_reason() {
        let seconds = |status, asked| rest_after(status, asked).map(|rest| rest.as_secs());
        assert_eq!(seconds(429, Some("90")), Some(90));
        assert_eq!(seconds(429, Some("0")), Some(1));
        assert_eq!(seconds(429, Some("99999999")), Some(86400));
        for asked in [None, Some("Wed, 21 Oct 2015 07:28:00 GMT"), Some("-3")] {
            assert_eq!(seconds(429, asked), Some(3600));
        }
        assert_eq!(
            [403, 503].map(|status| seconds(status, None)),
            [Some(900); 2]
        );
        assert_eq!(
            [200, 301, 404].map(|status| seconds(status, None)),
            [None; 3]
        );
    }
}

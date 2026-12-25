/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.674977
+ Revised: 	2026/12/25 16:38:39.346251
*/

//! Asking again when a service is only out of breath.
//!
//! What may pass is asked again: too many requests, a server's error, and a connection that
//! couldn't be made. An answer that didn't come in time isn't: the request may have arrived, and
//! whoever waits here would wait the whole time over again.

use std::future::Future;
use std::time::Duration;

use serde::Serialize;

use crate::{Client, Extras, Reply, Unanswered};

const TRIES: u32 = 3;
const FIRST_PAUSE: f64 = 0.5;
/// A service may ask for a longer pause than anyone waits for a page.
const LONGEST_PAUSE: f64 = 8.0;

const fn may_pass(status: u16) -> bool {
    matches!(status, 429 | 500 | 502 | 503 | 504)
}

/// How long to wait after so many tries. What the service asks for counts when it is a number.
fn pause(tries: u32, asked: Option<&str>) -> Duration {
    let asked = asked.and_then(|text| text.trim().parse::<f64>().ok());
    let seconds = asked.filter(|seconds| seconds.is_finite());
    Duration::from_secs_f64(seconds.map_or_else(
        || FIRST_PAUSE * f64::from(1_u32 << (tries - 1)),
        |seconds| seconds.clamp(0.0, LONGEST_PAUSE),
    ))
}

/// Asks up to three times. The last answer counts, also when it is a refusal.
async fn insisted<F>(
    (service, path): (&str, &str),
    ask: impl Fn() -> F,
) -> Result<Reply, Unanswered>
where
    F: Future<Output = Result<Reply, Unanswered>>,
{
    for tries in 1..TRIES {
        let (reason, wait) = match ask().await {
            Ok(reply) if may_pass(reply.status) => (
                reply.status.to_string(),
                pause(tries, reply.retry_after.as_deref()),
            ),
            Err(Unanswered::NotReached(_)) => ("no connection".to_owned(), pause(tries, None)),
            settled => return settled,
        };
        tracing::warn!("{service}: {reason} for {path}, try {tries} of {TRIES}; again in {wait:?}");
        tokio::time::sleep(wait).await;
    }
    ask().await
}

impl Client {
    /// `GET` of `base` and `path`, tried again when it may help. `service` is for the log, which
    /// never has the query: it can hold a key.
    ///
    /// # Errors
    ///
    /// When nothing answers.
    pub async fn get_insisting(
        &self,
        (service, base, path): (&str, &str, &str),
        extras: Extras<'_>,
    ) -> Result<Reply, Unanswered> {
        let address = format!("{base}{path}");
        insisted((service, path), || self.get(&address, extras)).await
    }

    /// `POST` with a JSON body, tried again when it may help.
    ///
    /// # Errors
    ///
    /// When nothing answers.
    pub async fn post_insisting(
        &self,
        (service, base, path): (&str, &str, &str),
        body: &(impl Serialize + Sync),
    ) -> Result<Reply, Unanswered> {
        let address = format!("{base}{path}");
        let ask = || self.post_json(&address, body, Extras::default());
        insisted((service, path), ask).await
    }
}

#[cfg(test)]
mod tests {
    use super::pause;

    #[test]
    fn a_pause_is_what_the_service_asks_for_within_reason() {
        let wait = |tries, asked| pause(tries, asked).as_secs_f64();
        let close = |one: f64, other: f64| (one - other).abs() < 1e-9;
        assert!(close(wait(1, None), 0.5) && close(wait(2, None), 1.0));
        assert!(close(wait(1, Some("3")), 3.0) && close(wait(1, Some("0.25")), 0.25));
        assert!(close(wait(1, Some("3600")), 8.0) && close(wait(1, Some("-4")), 0.0));
        for odd in ["nan", "inf", "Wed, 21 Oct 2015 07:28:00 GMT", ""] {
            assert!(close(wait(2, Some(odd)), 1.0), "{odd}");
        }
    }
}

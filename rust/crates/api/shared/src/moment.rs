/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:50.963620
+ Revised: 	2026/12/25 14:35:50.963620
*/

//! Moments in answers, written like the Python server's: `2026-01-02T03:04:05.000006Z`, without a
//! fraction when there is none.

use chrono::{DateTime, Utc};
use serde::Serializer;

/// Writes a moment. For `#[serde(serialize_with)]`.
///
/// # Errors
///
/// When the serializer fails.
pub fn moment<S: Serializer>(moment: &DateTime<Utc>, to: S) -> Result<S::Ok, S::Error> {
    let whole = moment.timestamp_subsec_micros() == 0;
    let form = if whole {
        "%Y-%m-%dT%H:%M:%SZ"
    } else {
        "%Y-%m-%dT%H:%M:%S%.6fZ"
    };
    to.collect_str(&moment.format(form))
}

/// Writes a moment that may be missing. For `#[serde(serialize_with)]`.
///
/// # Errors
///
/// When the serializer fails.
pub fn some_moment<S: Serializer>(given: &Option<DateTime<Utc>>, to: S) -> Result<S::Ok, S::Error> {
    match given {
        Some(given) => moment(given, to),
        None => to.serialize_none(),
    }
}
